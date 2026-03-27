use anchor_lang::prelude::*;
use anchor_lang::{AnchorDeserialize, AnchorSerialize, Discriminator};
use anchor_lang::solana_program::program_error::ProgramError;
use anchor_lang::solana_program::program_option::COption;
use anchor_lang::system_program; // for system_program::transfer and system_program::Transfer
//use std::io::Cursor;

use anchor_spl::{
    associated_token::AssociatedToken,
    token::{self, Burn, Mint, MintTo, Token, TokenAccount, Transfer},
};

declare_id!("DGGTojLqQoTpH3PE1sPies8w8SjoEPkXkCMxnJNR8ZKH"); // <-- set to your deployed devnet Program ID
//declare_id!("CStX9ScRinhwjwqyZFr7FtBZn9okcNt2Mq4vXx5rsUxk");
// ──────────────────────────────────────────────────────────────────────────────
// CONSTANTS & SEEDS
// ──────────────────────────────────────────────────────────────────────────────
pub const SEED_CONFIG: &[u8] = b"config";
pub const SEED_VAULT_AUTH: &[u8] = b"vault";
pub const SEED_REWARDS_AUTH: &[u8] = b"rewards"; 
pub const MAX_BPS: u16 = 10_000;
pub const SEED_LIMITS: &[u8] = b"limits";
pub const SEED_BLACKLIST: &[u8] = b"bl";
pub const SEED_SYNC_RECEIPT: &[u8] = b"sync";
pub const OWNERS_MAX: usize = 5; 

// ──────────────────────────────────────────────────────────────────────────────
// ACCOUNTS
// ──────────────────────────────────────────────────────────────────────────────

#[account]
pub struct Config {
    /// authority allowed to update params, sweep, pause
    pub owners_len: u8,
    pub owners: [Pubkey; OWNERS_MAX],

    /// mints (fixed after init)
    pub tgbw_mint: Pubkey,
    pub tiger_mint: Pubkey,

    /// exchange rate: Tiger per 1 TGBW (rational number)
    /// tiger_out = tgbw_in * rate_num * 10^tiger_dec / (rate_den * 10^tgbw_dec)
    pub rate_num: u64,
    pub rate_den: u64,

    /// Redeem fee (Tiger -> TGBW): total fee in bps, split into burn & rewards
    pub redeem_fee_bps_total: u16, // e.g., 500 for 5%
    pub redeem_fee_bps_burn: u16,  // e.g., 300 for 3%
    pub redeem_fee_bps_rewards: u16, // e.g., 200 for 2%

    /// program state
    pub paused: bool,

    /// PDA bumps
    pub bump_config: u8,
    pub bump_vault_auth: u8,

    // padding for future upgrades (defensive)
    pub _reserved: [u8; 32],

    // limits (0 disables)
    pub max_per_tx_tiger: u64,     // cap Tiger amounts per tx (buy/redeem/fee spend context)
    pub max_per_tx_tgbw:  u64,     // cap TGBW amounts per tx (buy)
    pub per_wallet_cap_tiger: u64, // cumulative Tiger spent/minted per wallet
    pub cooldown_secs: u32,        // min seconds between user ops
    pub enforce_caps: bool,        // master switch for per-wallet caps/cooldown
}

impl Config {
    pub const LEN: usize = 8   // disc
        + 1                    // owners_len
        + (32 * OWNERS_MAX)    // owners array
        + 32 + 32              // tgbw_mint, tiger_mint
        + 8 + 8                // rate_num, rate_den
        + 2 + 2 + 2            // redeem fees
        + 1                    // paused
        + 1 + 1                // bump_config, bump_vault_auth
        + 32                   // _reserved
        + 8 + 8 + 8            // caps
        + 4                    // cooldown_secs
        + 1;                   // enforce_caps
}

#[account]
pub struct UserLimits {
    pub config: Pubkey,
    pub user: Pubkey,
    pub total_tiger_minted: u64,  // e.g. via buy
    pub last_action_ts: i64,      // unix ts
    pub bump: u8,
    pub _reserved: [u8; 23],      // total size: 8(discr)+32+32+8+8+1+23 = 112 bytes
}


#[account]
pub struct BlacklistFlag {
    pub config: Pubkey,
    pub user: Pubkey,
    pub banned: bool,
    pub bump: u8,
    pub _reserved: [u8; 6], // 8+32+32+1+1+6 = 80 bytes
}

#[account]
pub struct SyncReceipt {
    pub config: Pubkey,
    pub user: Pubkey,
    pub event_hash: [u8; 32],
    pub delta_i64: i64,
    pub ts: i64,
    pub bump: u8,
    pub _reserved: [u8; 7], // pad to 8-byte alignment / future use
}

impl SyncReceipt {
    pub const LEN: usize = 8  // disc
        + 32                  // config
        + 32                  // user
        + 32                  // event_hash
        + 8                   // delta_i64
        + 8                   // ts
        + 1                   // bump
        + 7;                  // _reserved
}


// ──────────────────────────────────────────────────────────────────────────────
// PROGRAM
// ──────────────────────────────────────────────────────────────────────────────

#[program]
pub mod tiger {
    use super::*;

    // Initialize config + create ATAs for vault authority.
    pub fn initialize(
        ctx: Context<Initialize>,
        params: InitParams,
    ) -> Result<()> {
        require!(params.redeem_fee_bps_total <= MAX_BPS, ErrorCode::BadBps);
        require!(params.redeem_fee_bps_burn + params.redeem_fee_bps_rewards == params.redeem_fee_bps_total, ErrorCode::BadBpsSplit);
        require!(params.rate_den > 0, ErrorCode::BadRate);
        require!(params.rate_num > 0, ErrorCode::BadRate);

        let config = &mut ctx.accounts.config;
        config.owners_len = 1;
        config.owners = [Pubkey::default(); OWNERS_MAX];
        config.owners[0] = ctx.accounts.authority.key();

        config.tgbw_mint = ctx.accounts.tgbw_mint.key();
        config.tiger_mint = ctx.accounts.tiger_mint.key();
        config.rate_num = params.rate_num;
        config.rate_den = params.rate_den;
        config.redeem_fee_bps_total = params.redeem_fee_bps_total;
        config.redeem_fee_bps_burn = params.redeem_fee_bps_burn;
        config.redeem_fee_bps_rewards = params.redeem_fee_bps_rewards;
        config.paused = false;
        config.bump_config = ctx.bumps.config;
        config.bump_vault_auth = ctx.bumps.vault_auth;
        config.max_per_tx_tiger = 0;
        config.max_per_tx_tgbw = 0;
        config.per_wallet_cap_tiger = 0;
        config.cooldown_secs = 0;
        config.enforce_caps = false;

        // Safety: ensure Tiger mint authority is the vault PDA (so program can mint)
        match ctx.accounts.tiger_mint.mint_authority {
            COption::Some(auth) => {
                require_keys_eq!(auth, ctx.accounts.vault_auth.key(), ErrorCode::WrongMintAuthority);
            }
            COption::None => return err!(ErrorCode::MissingMintAuthority),
        }

        match ctx.accounts.tiger_mint.freeze_authority {
            COption::Some(fa) => {
                require_keys_eq!(fa, ctx.accounts.vault_auth.key(), ErrorCode::WrongFreezeAuthority);
            }
            COption::None => {}
        }

        // TGBW does not need mint authority; we will burn from our own vault when required.
        emit!(Initialized {
            first_owner: ctx.accounts.authority.key(),
            tgbw_mint: config.tgbw_mint,
            tiger_mint: config.tiger_mint,
        });
        Ok(())
    }

    // Admin can update splits, rates, pause.
    pub fn set_params(ctx: Context<SetParams>, p: UpdateParams) -> Result<()> {
        let auth = ctx.accounts.authority.key();
        let cfg = &mut ctx.accounts.config;
        assert_owner(cfg, &auth)?;

        if let Some(rate_num) = p.rate_num {
            require!(rate_num > 0, ErrorCode::BadRate); // NEW
            cfg.rate_num = rate_num;
        }
        if let Some(rate_den) = p.rate_den {
            require!(rate_den > 0, ErrorCode::BadRate);
            cfg.rate_den = rate_den;
        }

        if let Some(total) = p.redeem_fee_bps_total {
            require!(total <= MAX_BPS, ErrorCode::BadBps);
            cfg.redeem_fee_bps_total = total;
        }
        if let Some(burn) = p.redeem_fee_bps_burn {
            cfg.redeem_fee_bps_burn = burn;
        }
        if let Some(rew) = p.redeem_fee_bps_rewards {
            cfg.redeem_fee_bps_rewards = rew;
        }
        require!(cfg.redeem_fee_bps_burn + cfg.redeem_fee_bps_rewards == cfg.redeem_fee_bps_total, ErrorCode::BadBpsSplit);

        if let Some(paused) = p.paused {
            cfg.paused = paused;
        }
        if let Some(v) = p.max_per_tx_tiger { cfg.max_per_tx_tiger = v; }
        if let Some(v) = p.max_per_tx_tgbw  { cfg.max_per_tx_tgbw  = v; }
        if let Some(v) = p.per_wallet_cap_tiger { cfg.per_wallet_cap_tiger = v; }
        if let Some(v) = p.cooldown_secs    { cfg.cooldown_secs    = v; }
        if let Some(v) = p.enforce_caps     { cfg.enforce_caps     = v; }

        emit!(ParamsUpdated{
            rate_num: cfg.rate_num,
            rate_den: cfg.rate_den,
            redeem_fee_bps_total: cfg.redeem_fee_bps_total,
            redeem_fee_bps_burn: cfg.redeem_fee_bps_burn,
            redeem_fee_bps_rewards: cfg.redeem_fee_bps_rewards,
            paused: cfg.paused,
        });
        Ok(())
    }

    // BUY: user pays TGBW to vault; program mints Tiger to user at (configurable) rate.
    // - No burn on buy.
    pub fn buy_tiger(ctx: Context<BuyTiger>, tgbw_amount: u64) -> Result<()> {
        let cfg = &ctx.accounts.config;
        require!(!cfg.paused, ErrorCode::Paused);
        require!(tgbw_amount > 0, ErrorCode::ZeroAmount);

        // Max per tx (TGBW in)
        if cfg.enforce_caps && cfg.max_per_tx_tgbw > 0 {
            require!(tgbw_amount <= cfg.max_per_tx_tgbw, ErrorCode::PerTxCapExceeded);
        }

        // Blacklist
        require!(!ctx.accounts.blacklist.banned, ErrorCode::Blacklisted);

        // Cooldown
        if cfg.enforce_caps && cfg.cooldown_secs > 0 {
            let now = ctx.accounts.clock.unix_timestamp;
            let last = ctx.accounts.limits.last_action_ts;
            require!(now - last >= cfg.cooldown_secs as i64, ErrorCode::Cooldown);
        }

        // Transfer user's TGBW -> vault
        let cpi_ctx = CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.user_tgbw_ata.to_account_info(),
                to: ctx.accounts.vault_tgbw_ata.to_account_info(),
                authority: ctx.accounts.user.to_account_info(),
            },
        );
        token::transfer(cpi_ctx, tgbw_amount)?;

        // Compute Tiger mint amount using rational rate & decimals
        let tiger_dec: u8 = ctx.accounts.tiger_mint.decimals;
        let tgbw_dec:  u8 = ctx.accounts.tgbw_mint.decimals;
        let tiger_amount = compute_tiger_out(
            tgbw_amount, tgbw_dec, tiger_dec, cfg.rate_num, cfg.rate_den
        )?;

        // Guard: still the PDA is the mint authority
        require!(
            ctx.accounts.tiger_mint.mint_authority == COption::Some(ctx.accounts.vault_auth.key()),
            ErrorCode::WrongMintAuthority
        );

        // Mint Tiger -> user (mint authority is the vault PDA)

        // 1) Recycle from treasury as much as possible
        let available = ctx.accounts.tiger_treasury_ata.amount;
        let from_treasury = core::cmp::min(available, tiger_amount);

        if from_treasury > 0 {
            let vault_seeds: &[&[u8]] = &[
                SEED_VAULT_AUTH,
                &cfg.key().to_bytes(),
                &[cfg.bump_vault_auth],
            ];
            let signer = &[vault_seeds];

            let cpi_transfer = CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.tiger_treasury_ata.to_account_info(),
                    to:   ctx.accounts.user_tiger_ata.to_account_info(),
                    authority: ctx.accounts.vault_auth.to_account_info(),
                },
                signer,
            );
            token::transfer(cpi_transfer, from_treasury)?;
        }

        // 2) If still short, mint the remainder
        let remaining = tiger_amount.saturating_sub(from_treasury);
        if remaining > 0 {

            let vault_seeds: &[&[u8]] = &[
                SEED_VAULT_AUTH,
                &cfg.key().to_bytes(),
                &[cfg.bump_vault_auth],
            ];
            let signer = &[vault_seeds];

            let cpi_mint = CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                MintTo {
                    mint: ctx.accounts.tiger_mint.to_account_info(),
                    to:   ctx.accounts.user_tiger_ata.to_account_info(),
                    authority: ctx.accounts.vault_auth.to_account_info(),
                },
                signer,
            );
            token::mint_to(cpi_mint, remaining)?;
        }

        // Update per-wallet counters
        let limits = &mut ctx.accounts.limits;
        limits.config = cfg.key();
        limits.user = ctx.accounts.user.key();
        limits.bump = ctx.bumps.limits;

        limits.total_tiger_minted = limits.total_tiger_minted.saturating_add(tiger_amount);
        limits.last_action_ts = ctx.accounts.clock.unix_timestamp;

        // Per-wallet cap on Tiger minted
        if cfg.enforce_caps && cfg.per_wallet_cap_tiger > 0 {
            require!(limits.total_tiger_minted <= cfg.per_wallet_cap_tiger, ErrorCode::PerWalletCapExceeded);
        }

        emit!(BoughtTiger{
            user: ctx.accounts.user.key(),
            tgbw_in: tgbw_amount,
            tiger_out: tiger_amount
        });
        Ok(())
    }

    pub fn sync_tiger(
        ctx: Context<SyncTiger>,
        event_hash: [u8; 32],
        delta: i64,
    ) -> Result<()> {
        let cfg = &ctx.accounts.config;
        require!(!cfg.paused, ErrorCode::Paused);
        require!(delta != 0, ErrorCode::ZeroAmount);

        // Only owners (server signer) can call this
        assert_owner(&ctx.accounts.config, &ctx.accounts.authority.key())?;

        // Blacklist still applies (server can't sync banned users)
        require!(!ctx.accounts.blacklist.banned, ErrorCode::Blacklisted);

        // Cooldown (server sync should respect it if enforce_caps enabled)
        if cfg.enforce_caps && cfg.cooldown_secs > 0 {
            let now = ctx.accounts.clock.unix_timestamp;
            let last = ctx.accounts.limits.last_action_ts;
            require!(now - last >= cfg.cooldown_secs as i64, ErrorCode::Cooldown);
        }

        // Per-tx cap (reuse existing knob)
        let abs_delta: u64 = delta
            .unsigned_abs()
            .try_into()
            .map_err(|_| ErrorCode::Overflow)?;

        if cfg.enforce_caps && cfg.max_per_tx_tiger > 0 {
            require!(abs_delta <= cfg.max_per_tx_tiger, ErrorCode::PerTxCapExceeded);
        }

        // Create receipt (init does replay protection for us)
        let receipt = &mut ctx.accounts.receipt;
        receipt.config = cfg.key();
        receipt.user = ctx.accounts.user.key();
        receipt.event_hash = event_hash;
        receipt.delta_i64 = delta;
        receipt.ts = ctx.accounts.clock.unix_timestamp;
        receipt.bump = ctx.bumps.receipt;

        let vault_seeds: &[&[u8]] = &[
            SEED_VAULT_AUTH,
            &cfg.key().to_bytes(),
            &[cfg.bump_vault_auth],
        ];
        let signer = &[vault_seeds];

        if delta > 0 {
            // CREDIT: recycle from treasury first, then mint remainder
            let mint_amount: u64 = delta.try_into().map_err(|_| ErrorCode::Overflow)?;

            let available = ctx.accounts.tiger_treasury_ata.amount;
            let from_treasury = core::cmp::min(available, mint_amount);

            if from_treasury > 0 {
                let cpi_transfer = CpiContext::new_with_signer(
                    ctx.accounts.token_program.to_account_info(),
                    Transfer {
                        from: ctx.accounts.tiger_treasury_ata.to_account_info(),
                        to:   ctx.accounts.user_tiger_ata.to_account_info(),
                        authority: ctx.accounts.vault_auth.to_account_info(),
                    },
                    signer,
                );
                token::transfer(cpi_transfer, from_treasury)?;
            }

            let remaining = mint_amount.saturating_sub(from_treasury);
            if remaining > 0 {
                // mint remainder (requires tiger_mint writable and vault_auth is mint authority)
                require!(
                    ctx.accounts.tiger_mint.mint_authority == COption::Some(ctx.accounts.vault_auth.key()),
                    ErrorCode::WrongMintAuthority
                );

                let cpi_mint = CpiContext::new_with_signer(
                    ctx.accounts.token_program.to_account_info(),
                    MintTo {
                        mint: ctx.accounts.tiger_mint.to_account_info(),
                        to:   ctx.accounts.user_tiger_ata.to_account_info(),
                        authority: ctx.accounts.vault_auth.to_account_info(),
                    },
                    signer,
                );
                token::mint_to(cpi_mint, remaining)?;
            }

        } else {
            // DEBIT: move Tiger from user -> treasury using vault_auth as DELEGATE
            let spend_amount: u64 = (-delta).try_into().map_err(|_| ErrorCode::Overflow)?;

            // Hard check: vault_auth must actually be the delegate and allowance must be enough
            match ctx.accounts.user_tiger_ata.delegate {
                COption::Some(d) => require_keys_eq!(d, ctx.accounts.vault_auth.key(), ErrorCode::MissingDelegate),
                COption::None => return err!(ErrorCode::MissingDelegate),
            }
            require!(
                ctx.accounts.user_tiger_ata.delegated_amount >= spend_amount,
                ErrorCode::InsufficientDelegatedAllowance
            );

            let cpi_transfer = CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.user_tiger_ata.to_account_info(),
                    to:   ctx.accounts.tiger_treasury_ata.to_account_info(),
                    authority: ctx.accounts.vault_auth.to_account_info(), // delegate signs
                },
                signer,
            );
            token::transfer(cpi_transfer, spend_amount)?;
        }
        // Update per-wallet limits (cooldown always updated when enforce_caps enabled)
        let limits = &mut ctx.accounts.limits;
        limits.config = cfg.key();
        limits.user = ctx.accounts.user.key();
        limits.bump = ctx.bumps.limits;

        // If delta > 0, it counts toward "total minted/credited"
        if delta > 0 {
            let mint_amount: u64 = delta.try_into().map_err(|_| ErrorCode::Overflow)?;
            limits.total_tiger_minted = limits.total_tiger_minted.saturating_add(mint_amount);

            if cfg.enforce_caps && cfg.per_wallet_cap_tiger > 0 {
                require!(limits.total_tiger_minted <= cfg.per_wallet_cap_tiger, ErrorCode::PerWalletCapExceeded);
            }
        }

        // Always set last_action_ts (so cooldown applies to both credit and debit)
        limits.last_action_ts = ctx.accounts.clock.unix_timestamp;

        emit!(SyncedTiger {
            user: ctx.accounts.user.key(),
            event_hash,
            delta,
        });

        Ok(())
    }



    // CLAIM: player-signed mint of TIGER to the user (for off-chain gameplay winnings).
    pub fn claim_tiger(ctx: Context<ClaimTiger>, tiger_amount: u64) -> Result<()> {
        let cfg = &ctx.accounts.config;
        require!(!cfg.paused, ErrorCode::Paused);
        require!(tiger_amount > 0, ErrorCode::ZeroAmount);

       // No owner gate: user signs (like buy/redeem)

        // Max per tx (Tiger amount)
        if cfg.enforce_caps && cfg.max_per_tx_tiger > 0 {
            require!(tiger_amount <= cfg.max_per_tx_tiger, ErrorCode::PerTxCapExceeded);
        }

        // Blacklist
        require!(!ctx.accounts.blacklist.banned, ErrorCode::Blacklisted);

        // Cooldown
        if cfg.enforce_caps && cfg.cooldown_secs > 0 {
            let now = ctx.accounts.clock.unix_timestamp;
            let last = ctx.accounts.limits.last_action_ts;
            require!(now - last >= cfg.cooldown_secs as i64, ErrorCode::Cooldown);
        }

        // Mint TIGER to user (vault_auth is mint authority)
        require!(
            ctx.accounts.tiger_mint.mint_authority == COption::Some(ctx.accounts.vault_auth.key()),
            ErrorCode::WrongMintAuthority
        );

        let vault_seeds: &[&[u8]] = &[
            SEED_VAULT_AUTH,
            &cfg.key().to_bytes(),
            &[cfg.bump_vault_auth],
        ];
        let signer = &[vault_seeds];

        let cpi_mint = CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            MintTo {
                mint: ctx.accounts.tiger_mint.to_account_info(),
                to:   ctx.accounts.user_tiger_ata.to_account_info(),
                authority: ctx.accounts.vault_auth.to_account_info(),
            },
            signer,
        );
        token::mint_to(cpi_mint, tiger_amount)?;

        // Update per-wallet counters (so caps apply to claim too)
        let limits = &mut ctx.accounts.limits;
        limits.config = cfg.key();
        limits.user = ctx.accounts.user.key();
        limits.bump = ctx.bumps.limits;
        limits.total_tiger_minted = limits.total_tiger_minted.saturating_add(tiger_amount);
        limits.last_action_ts = ctx.accounts.clock.unix_timestamp;

        // Per-wallet cap on Tiger minted
        if cfg.enforce_caps && cfg.per_wallet_cap_tiger > 0 {
            require!(limits.total_tiger_minted <= cfg.per_wallet_cap_tiger, ErrorCode::PerWalletCapExceeded);
        }

        emit!(ClaimedTiger {
            user: ctx.accounts.user.key(),
            tiger_out: tiger_amount
        });

        Ok(())
    }

    // REDEEM: user’s TIGER is recycled to treasury; vault sends TGBW minus fee; burn fee portion of TGBW.
    pub fn redeem_tgbw(ctx: Context<RedeemTgbw>, tiger_in: u64) -> Result<()> {
        let cfg = &ctx.accounts.config;

        let (rewards_auth_pda, _) =
            Pubkey::find_program_address(&[SEED_REWARDS_AUTH, cfg.key().as_ref()], &crate::id());
        require_keys_eq!(ctx.accounts.tgbw_rewards_ata.owner, rewards_auth_pda, ErrorCode::InvalidAccount);


        require!(!cfg.paused, ErrorCode::Paused);
        require!(tiger_in > 0, ErrorCode::ZeroAmount);

        require_keys_eq!(ctx.accounts.vault_tgbw_ata.mint,  ctx.accounts.tgbw_mint.key(),  ErrorCode::InvalidAccount);
        require_keys_eq!(ctx.accounts.vault_tgbw_ata.owner, ctx.accounts.vault_auth.key(), ErrorCode::InvalidAccount);

        require_keys_eq!(ctx.accounts.tgbw_rewards_ata.mint,  ctx.accounts.tgbw_mint.key(),  ErrorCode::InvalidAccount);

        require_keys_eq!(ctx.accounts.user_tiger_ata.owner, ctx.accounts.user.key(),      ErrorCode::InvalidAccount);
        require_keys_eq!(ctx.accounts.user_tiger_ata.mint,  ctx.accounts.tiger_mint.key(), ErrorCode::InvalidAccount);

        require_keys_eq!(ctx.accounts.user_tgbw_ata.owner, ctx.accounts.user.key(),      ErrorCode::InvalidAccount);
        require_keys_eq!(ctx.accounts.user_tgbw_ata.mint,  ctx.accounts.tgbw_mint.key(), ErrorCode::InvalidAccount);

        require_keys_eq!(ctx.accounts.tiger_treasury_ata.mint,  ctx.accounts.tiger_mint.key(), ErrorCode::InvalidAccount);
        require_keys_eq!(ctx.accounts.tiger_treasury_ata.owner, ctx.accounts.vault_auth.key(), ErrorCode::InvalidAccount);

        // Max per tx (Tiger input)
        if cfg.enforce_caps && cfg.max_per_tx_tiger > 0 {
            require!(tiger_in <= cfg.max_per_tx_tiger, ErrorCode::PerTxCapExceeded);
        }

        // Blacklist
        require!(!ctx.accounts.blacklist.banned, ErrorCode::Blacklisted);

        // Cooldown
        if cfg.enforce_caps && cfg.cooldown_secs > 0 {
            let now = ctx.accounts.clock.unix_timestamp;
            let last = ctx.accounts.limits.last_action_ts;
            require!(now - last >= cfg.cooldown_secs as i64, ErrorCode::Cooldown);
        }

       // Recycle Tiger: move from user -> program treasury (no supply change)
        let recycle_ctx = CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.user_tiger_ata.to_account_info(),
                to:   ctx.accounts.tiger_treasury_ata.to_account_info(),
                authority: ctx.accounts.user.to_account_info(),
            },
        );
        token::transfer(recycle_ctx, tiger_in)?;

        // Compute TGBW out using inverse of rate
        let tiger_dec: u8 = ctx.accounts.tiger_mint.decimals;
        let tgbw_dec:  u8 = ctx.accounts.tgbw_mint.decimals;
        let tgbw_gross = compute_tgbw_out(
            tiger_in, tgbw_dec, tiger_dec, cfg.rate_num, cfg.rate_den
        )?;

        // Apply fee splits
        let fee_total = (tgbw_gross as u128) * (cfg.redeem_fee_bps_total as u128) / (MAX_BPS as u128);
        let fee_burn = (tgbw_gross as u128) * (cfg.redeem_fee_bps_burn as u128) / (MAX_BPS as u128);
        let fee_rewards = fee_total - fee_burn;
        let tgbw_net = (tgbw_gross as u128) - fee_total;

        let fee_burn_u64 = u64::try_from(fee_burn).map_err(|_| ErrorCode::Overflow)?;
        let fee_rewards_u64 = u64::try_from(fee_rewards).map_err(|_| ErrorCode::Overflow)?;
        let tgbw_net_u64 = u64::try_from(tgbw_net).map_err(|_| ErrorCode::Overflow)?;

        let vault_seeds: &[&[u8]] = &[
            SEED_VAULT_AUTH,
            &cfg.key().to_bytes(),
            &[cfg.bump_vault_auth],
        ];
        let signer = &[vault_seeds];

        // 1) Send net to user
        let ctx_transfer_net = CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.vault_tgbw_ata.to_account_info(),
                to: ctx.accounts.user_tgbw_ata.to_account_info(),
                authority: ctx.accounts.vault_auth.to_account_info(),
            },
            signer,
        );
        token::transfer(ctx_transfer_net, tgbw_net_u64)?;

        // 2) Fee: rewards portion -> TGBW rewards ATA
        if fee_rewards_u64 > 0 {
            let ctx_transfer_fee = CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.vault_tgbw_ata.to_account_info(),
                    to: ctx.accounts.tgbw_rewards_ata.to_account_info(),
                    authority: ctx.accounts.vault_auth.to_account_info(),
                },
                signer,
            );
            token::transfer(ctx_transfer_fee, fee_rewards_u64)?;
        }

        // 3) Fee: burn portion from vault
        if fee_burn_u64 > 0 {
            let ctx_burn_fee = CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Burn {
                    mint: ctx.accounts.tgbw_mint.to_account_info(),
                    from: ctx.accounts.vault_tgbw_ata.to_account_info(),
                    authority: ctx.accounts.vault_auth.to_account_info(),
                },
                signer,
            );
            token::burn(ctx_burn_fee, fee_burn_u64)?;
        }

        let limits = &mut ctx.accounts.limits;
        limits.config = cfg.key();
        limits.user = ctx.accounts.user.key();
        limits.bump = ctx.bumps.limits;
        limits.last_action_ts = ctx.accounts.clock.unix_timestamp;

        emit!(RedeemedTgbw{
            user: ctx.accounts.user.key(),
            tiger_in,
            tgbw_out_net: tgbw_net_u64,
            fee_burn: fee_burn_u64,
            fee_rewards: fee_rewards_u64
        });
        Ok(())
    }

    // Admin sweep rewards to some destination (e.g., distributor)
    pub fn sweep_rewards(ctx: Context<SweepRewards>, amount: u64) -> Result<()> {
        let cfg = &ctx.accounts.config;
        assert_owner(&ctx.accounts.config, &ctx.accounts.authority.key())?;

        // Sign with rewards_auth PDA (owner of rewards ATAs)
        let seeds: &[&[u8]] = &[
            SEED_REWARDS_AUTH,
            &cfg.key().to_bytes(),
            &[ctx.bumps.rewards_auth],
        ];
        let signer = &[seeds];

        let (from, to) = (&ctx.accounts.tgbw_rewards_ata, &ctx.accounts.dest_tgbw_ata);

        let cpi = CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: from.to_account_info(),
                to: to.to_account_info(),
                authority: ctx.accounts.rewards_auth.to_account_info(),
            },
            signer,
        );
        token::transfer(cpi, amount)?;
        Ok(())
    }

    pub fn ensure_user_state(ctx: Context<EnsureUserState>) -> Result<()> {
        // If the accounts were just created, set their fields; if they already existed, these writes are idempotent.
        let cfg = &ctx.accounts.config;

        let f = &mut ctx.accounts.blacklist;
        f.config = cfg.key();
        f.user = ctx.accounts.user.key();
        f.bump = ctx.bumps.blacklist;

        let l = &mut ctx.accounts.limits;
        l.config = cfg.key();
        l.user = ctx.accounts.user.key();
        l.bump = ctx.bumps.limits;
        // leave counters/timestamps as-is if already present

        Ok(())
    }

    pub fn ensure_user_state_server_paid(ctx: Context<EnsureUserStateServerPaid>) -> Result<()> {
        assert_owner(&ctx.accounts.config, &ctx.accounts.authority.key())?;
        let cfg = &ctx.accounts.config;

        let f = &mut ctx.accounts.blacklist;
        f.config = cfg.key();
        f.user = ctx.accounts.target.key();
        f.bump = ctx.bumps.blacklist;

        let l = &mut ctx.accounts.limits;
        l.config = cfg.key();
        l.user = ctx.accounts.target.key();
        l.bump = ctx.bumps.limits;

        Ok(())
    }


    pub fn set_blacklist(ctx: Context<SetBlacklist>, banned: bool) -> Result<()> {
        assert_owner(&ctx.accounts.config, &ctx.accounts.authority.key())?;
        let f = &mut ctx.accounts.flag;
        f.config = ctx.accounts.config.key();
        f.user = ctx.accounts.target.key();
        f.banned = banned;
        f.bump = ctx.bumps.flag;
        Ok(())
    }

    pub fn add_owner(ctx: Context<ModifyOwners>, new_owner: Pubkey) -> Result<()> {
        let cfg = &mut ctx.accounts.config;
        assert_owner(cfg, &ctx.accounts.authority.key())?;
        add_owner_in_cfg(cfg, new_owner)?;
        emit!(OwnerAdded { owner: new_owner });
        Ok(())
    }

    pub fn remove_owner(ctx: Context<ModifyOwners>, old_owner: Pubkey) -> Result<()> {
        let cfg = &mut ctx.accounts.config;
        assert_owner(cfg, &ctx.accounts.authority.key())?;
        remove_owner_in_cfg(cfg, old_owner)?;
        emit!(OwnerRemoved { owner: old_owner });
        Ok(())
    }

    pub fn set_paused(ctx: Context<SetPaused>, paused: bool) -> Result<()> {
        let auth = ctx.accounts.authority.key();
        let cfg = &mut ctx.accounts.config;
        assert_owner(cfg, &auth)?;
        cfg.paused = paused;
        Ok(())
    }

    // Force-migrate: resize raw account and write a fresh Config (no old deserialize)
    pub fn migrate_config(ctx: Context<MigrateConfig>) -> Result<()> {
        // Sanity: TIGER mint authority must be the vault PDA
        match ctx.accounts.tiger_mint.mint_authority {
            anchor_lang::solana_program::program_option::COption::Some(auth) => {
                require_keys_eq!(auth, ctx.accounts.vault_auth.key(), ErrorCode::WrongMintAuthority);
            }
            anchor_lang::solana_program::program_option::COption::None => {
                return err!(ErrorCode::MissingMintAuthority)
            }
        }

        match ctx.accounts.tiger_mint.freeze_authority {
            COption::Some(fa) => {
                require_keys_eq!(fa, ctx.accounts.vault_auth.key(), ErrorCode::WrongFreezeAuthority);
            }
            COption::None => {}
        }

        // Recompute bumps
        let (_cfg_pda, bump_config) = Pubkey::find_program_address(&[SEED_CONFIG], &crate::id());
        let (_vault_pda, bump_vault) = Pubkey::find_program_address(
            &[SEED_VAULT_AUTH, ctx.accounts.config_ai.key().as_ref()],
            &crate::id()
        );

        // Grow to the new struct size (Anchor 0.31.x prefers resize over realloc)
        //ctx.accounts.config_ai.resize(Config::LEN)?;

        let mut owners_arr = [Pubkey::default(); OWNERS_MAX];
        owners_arr[0] = ctx.accounts.authority.key();

        let cfg = Config {
            owners_len: 1,
            owners: owners_arr,

            tgbw_mint: ctx.accounts.tgbw_mint.key(),
            tiger_mint: ctx.accounts.tiger_mint.key(),
            rate_num: 1000,
            rate_den: 1,
            redeem_fee_bps_total: 500,
            redeem_fee_bps_burn: 300,
            redeem_fee_bps_rewards: 200,
            paused: false,
            bump_config,
            bump_vault_auth: bump_vault,
            _reserved: [0u8; 32],
            max_per_tx_tiger: 0,
            max_per_tx_tgbw: 0,
            per_wallet_cap_tiger: 0,
            cooldown_secs: 0,
            enforce_caps: false,
        };

        // --- NEW: compute exact serialized size and resize accordingly ---
        let cfg_bytes = cfg
            .try_to_vec()
            .map_err(|_| ProgramError::AccountDataTooSmall)?;
        let needed_len: usize = 8 /*discriminator*/ + cfg_bytes.len();

        // ensure rent-exempt lamports for the *new* size
        let rent = Rent::get()?;
        let required_lamports = rent.minimum_balance(needed_len);
        let current_lamports  = ctx.accounts.config_ai.lamports();
        if current_lamports < required_lamports {
            let diff = required_lamports - current_lamports;
            system_program::transfer(
                CpiContext::new(
                    ctx.accounts.system_program.to_account_info(),
                    system_program::Transfer {
                        from: ctx.accounts.authority.to_account_info(),
                        to:   ctx.accounts.config_ai.to_account_info(),
                    },
                ),
                diff,
            )?;
        }

        // grow to exact size
        ctx.accounts.config_ai.resize(needed_len)?;

        // Write discriminator + serialized config (using the constant, not a method)
        {
            let mut data = ctx.accounts.config_ai.try_borrow_mut_data()?;

            // Correct usage in 0.31.x: this is a &'static [u8; 8]
            let disc = <Config as Discriminator>::DISCRIMINATOR;
           data[..8].copy_from_slice(&disc);

            // copy serialized config right after the 8-byte discriminator
            let dest = &mut data[8..8 + cfg_bytes.len()];
            dest.copy_from_slice(&cfg_bytes);

            // (optional) zero any trailing bytes if present
            for b in &mut data[8 + cfg_bytes.len()..] {
                *b = 0;
            }
        }

        emit!(Initialized {
            first_owner: owners_arr[0],
            tgbw_mint: cfg.tgbw_mint,
            tiger_mint: cfg.tiger_mint,
        });

        emit!(ConfigMigrated { new_len: needed_len as u32 });

        Ok(())
    }
}

// ──────────────────────────────────────────────────────────────────────────────
// CTX & PARAM TYPES
// ──────────────────────────────────────────────────────────────────────────────

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Debug)]
pub struct InitParams {
    pub rate_num: u64,
    pub rate_den: u64,
    pub redeem_fee_bps_total: u16,
    pub redeem_fee_bps_burn: u16,
    pub redeem_fee_bps_rewards: u16,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Debug, Default)]
pub struct UpdateParams {
    pub rate_num: Option<u64>,
    pub rate_den: Option<u64>,
    pub redeem_fee_bps_total: Option<u16>,
    pub redeem_fee_bps_burn: Option<u16>,
    pub redeem_fee_bps_rewards: Option<u16>,
    pub paused: Option<bool>,
    pub max_per_tx_tiger: Option<u64>,
    pub max_per_tx_tgbw: Option<u64>,
    pub per_wallet_cap_tiger: Option<u64>,
    pub cooldown_secs: Option<u32>,
    pub enforce_caps: Option<bool>,
}

// Initialize everything and create ATAs owned by the Vault PDA
#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(
        init,
        payer = authority,
        seeds = [SEED_CONFIG],
        bump,
        space = Config::LEN
    )]
    pub config: Account<'info, Config>,

    /// CHECK: PDA used as owner for vault token accounts and Tiger mint authority
    #[account(
        seeds = [SEED_VAULT_AUTH, config.key().as_ref()],
        bump
    )]
    pub vault_auth: UncheckedAccount<'info>,

    /// CHECK: PDA used as owner for rewards token accounts (separate owner to avoid ATA collisions)
    #[account(
        seeds = [SEED_REWARDS_AUTH, config.key().as_ref()],
        bump
    )]
    pub rewards_auth: UncheckedAccount<'info>,

    pub tgbw_mint: Account<'info, Mint>,
    pub tiger_mint: Box<Account<'info, Mint>>,

    // Program-owned token accounts (ATAs)

    // TGBW vault: owner = vault_auth
    #[account(
        init_if_needed,
        payer = authority,
        associated_token::mint = tgbw_mint,
        associated_token::authority = vault_auth
    )]
    pub vault_tgbw_ata: Account<'info, TokenAccount>,

    // TGBW rewards: owner = rewards_auth  (changed)
    #[account(
        init_if_needed,
        payer = authority,
        associated_token::mint = tgbw_mint,
        associated_token::authority = rewards_auth
    )]
    pub tgbw_rewards_ata: Account<'info, TokenAccount>,

    // Tiger treasury: owner = vault_auth
    #[account(
        init_if_needed,
        payer = authority,
        associated_token::mint = tiger_mint,
        associated_token::authority = vault_auth
    )]
    pub tiger_treasury_ata: Account<'info, TokenAccount>,

    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
pub struct SetParams<'info> {
    #[account(mut, seeds=[SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
#[instruction(event_hash: [u8; 32])]
pub struct SyncTiger<'info> {
    #[account(seeds = [SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,

    /// Server signer (must be an owner in Config)
    #[account(mut)]
    pub authority: Signer<'info>,

    /// CHECK: user being synced (does not need to sign)
    pub user: UncheckedAccount<'info>,

    /// CHECK: vault PDA (also mint authority and delegate target)
    #[account(seeds = [SEED_VAULT_AUTH, config.key().as_ref()], bump = config.bump_vault_auth)]
    pub vault_auth: UncheckedAccount<'info>,

    #[account(mut, constraint = tiger_mint.key() == config.tiger_mint @ ErrorCode::InvalidAccount)]
    pub tiger_mint: Account<'info, Mint>,

    #[account(
        mut,
        associated_token::mint = tiger_mint,
        associated_token::authority = vault_auth
    )]
    pub tiger_treasury_ata: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        constraint = user_tiger_ata.owner == user.key() @ ErrorCode::InvalidAccount,
        constraint = user_tiger_ata.mint == tiger_mint.key() @ ErrorCode::InvalidAccount
    )]
    pub user_tiger_ata: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        seeds = [SEED_BLACKLIST, config.key().as_ref(), user.key().as_ref()],
        bump,
        constraint = blacklist.config == config.key() @ ErrorCode::InvalidAccount
    )]
    pub blacklist: Box<Account<'info, BlacklistFlag>>,

     // per-user limits/cooldown (must already exist; created via ensure_user_state or server_paid)
    #[account(
        mut,
        seeds=[SEED_LIMITS, config.key().as_ref(), user.key().as_ref()],
        bump,
        constraint = limits.config == config.key() @ ErrorCode::InvalidAccount
    )]
    pub limits: Box<Account<'info, UserLimits>>,


    #[account(
        init,
        payer = authority,
        seeds = [SEED_SYNC_RECEIPT, config.key().as_ref(), user.key().as_ref(), &event_hash],
        bump,
        space = SyncReceipt::LEN
    )]
    pub receipt: Box<Account<'info, SyncReceipt>>,

    pub system_program: Program<'info, System>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub clock: Sysvar<'info, Clock>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
pub struct BuyTiger<'info> {
    #[account(seeds = [SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,

    /// CHECK: PDA that signs for vault-owned token accounts and is the TIGER mint authority;
    /// seeds = [SEED_VAULT_AUTH, config]
    #[account(seeds = [SEED_VAULT_AUTH, config.key().as_ref()], bump = config.bump_vault_auth)]
    pub vault_auth: UncheckedAccount<'info>,

    #[account(constraint = tgbw_mint.key() == config.tgbw_mint @ ErrorCode::InvalidAccount)]
    pub tgbw_mint: Box<Account<'info, Mint>>,

    #[account(mut, constraint = tiger_mint.key() == config.tiger_mint @ ErrorCode::InvalidAccount)]
    pub tiger_mint: Box<Account<'info, Mint>>,

    #[account(mut, associated_token::mint = tgbw_mint, associated_token::authority = vault_auth)]
    pub vault_tgbw_ata: Box<Account<'info, TokenAccount>>,

    #[account(mut, associated_token::mint = tiger_mint, associated_token::authority = vault_auth)]
    pub tiger_treasury_ata: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        constraint = user_tiger_ata.owner == user.key() @ ErrorCode::InvalidAccount,
        constraint = user_tiger_ata.mint == tiger_mint.key() @ ErrorCode::InvalidAccount
    )]
    pub user_tiger_ata: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        constraint = user_tgbw_ata.owner == user.key() @ ErrorCode::InvalidAccount,
        constraint = user_tgbw_ata.mint == tgbw_mint.key() @ ErrorCode::InvalidAccount
    )]
    pub user_tgbw_ata: Box<Account<'info, TokenAccount>>,

    // required blacklist (must already exist; created via ensure_user_state)
    #[account(
        mut,
        seeds = [SEED_BLACKLIST, config.key().as_ref(), user.key().as_ref()],
        bump,
        constraint = blacklist.config == config.key() @ ErrorCode::InvalidAccount
    )]
    pub blacklist: Box<Account<'info, BlacklistFlag>>,

    // per-user limits/cooldown (must already exist; created via ensure_user_state)
    #[account(
        mut,
        seeds=[SEED_LIMITS, config.key().as_ref(), user.key().as_ref()],
        bump,
        constraint = limits.config == config.key() @ ErrorCode::InvalidAccount
    )]
    pub limits: Box<Account<'info, UserLimits>>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub token_program: Program<'info, Token>,
    pub clock: Sysvar<'info, Clock>,
}

#[derive(Accounts)]
pub struct ClaimTiger<'info> {
    #[account(seeds = [SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,

    /// CHECK: PDA mint authority
    #[account(seeds = [SEED_VAULT_AUTH, config.key().as_ref()], bump = config.bump_vault_auth)]
    pub vault_auth: UncheckedAccount<'info>,

    #[account(mut, constraint = tiger_mint.key() == config.tiger_mint @ ErrorCode::InvalidAccount)]
    pub tiger_mint: Account<'info, Mint>,

    #[account(mut)]
    pub user: Signer<'info>,

    #[account(
        mut,
        constraint = user_tiger_ata.owner == user.key() @ ErrorCode::InvalidAccount,
        constraint = user_tiger_ata.mint == tiger_mint.key() @ ErrorCode::InvalidAccount
    )]
    pub user_tiger_ata: Account<'info, TokenAccount>,

    // required blacklist (must exist; created via ensure_user_state)
    #[account(
        mut,
        seeds = [SEED_BLACKLIST, config.key().as_ref(), user.key().as_ref()],
        bump,
        constraint = blacklist.config == config.key() @ ErrorCode::InvalidAccount
    )]
    pub blacklist: Account<'info, BlacklistFlag>,

    // required limits (must exist; created via ensure_user_state)
    #[account(
        mut,
        seeds = [SEED_LIMITS, config.key().as_ref(), user.key().as_ref()],
        bump,
        constraint = limits.config == config.key() @ ErrorCode::InvalidAccount
    )]
    pub limits: Account<'info, UserLimits>,

    pub token_program: Program<'info, Token>,
    pub clock: Sysvar<'info, Clock>,
}

#[derive(Accounts)]
pub struct RedeemTgbw<'info> {
    #[account(seeds = [SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,

    /// CHECK: PDA that signs vault ops
    #[account(seeds = [SEED_VAULT_AUTH, config.key().as_ref()], bump = config.bump_vault_auth)]
    pub vault_auth: UncheckedAccount<'info>,

    // Mints
    // Read-only: we only read decimals; no mint/burn of TIGER in this ix
    #[account(constraint = tiger_mint.key() == config.tiger_mint @ ErrorCode::InvalidAccount)]
    pub tiger_mint: Box<Account<'info, Mint>>,

    // We may BURN TGBW for the fee_burn portion -> supply changes -> must be writable
    #[account(mut, constraint = tgbw_mint.key() == config.tgbw_mint @ ErrorCode::InvalidAccount)]
    pub tgbw_mint: Box<Account<'info, Mint>>,

    // Vault TGBW ATA (mint = tgbw_mint, owner = vault_auth)
    #[account(
        mut,
        constraint = vault_tgbw_ata.mint == tgbw_mint.key() @ ErrorCode::InvalidAccount,
        constraint = vault_tgbw_ata.owner == vault_auth.key() @ ErrorCode::InvalidAccount
    )]
    pub vault_tgbw_ata: Box<Account<'info, TokenAccount>>,

    // NEW: Tiger treasury (mint = tiger_mint, owner = vault_auth)
    #[account(
        mut,
        associated_token::mint = tiger_mint,
        associated_token::authority = vault_auth
    )]
    pub tiger_treasury_ata: Box<Account<'info, TokenAccount>>,

    // Rewards TGBW ATA (prevents spoofing)
    #[account(
        mut,
        constraint = tgbw_rewards_ata.mint == tgbw_mint.key() @ ErrorCode::InvalidAccount
    )]
    pub tgbw_rewards_ata: Box<Account<'info, TokenAccount>>,

    // User ATAs
    #[account(
        mut,
        constraint = user_tiger_ata.owner == user.key() @ ErrorCode::InvalidAccount,
        constraint = user_tiger_ata.mint == tiger_mint.key() @ ErrorCode::InvalidAccount
    )]
    pub user_tiger_ata: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        constraint = user_tgbw_ata.owner == user.key() @ ErrorCode::InvalidAccount,
        constraint = user_tgbw_ata.mint == tgbw_mint.key() @ ErrorCode::InvalidAccount
    )]
    pub user_tgbw_ata: Box<Account<'info, TokenAccount>>,

    // required blacklist (must already exist; created via ensure_user_state)
    #[account(
        mut,
        seeds = [SEED_BLACKLIST, config.key().as_ref(), user.key().as_ref()],
        bump,
        constraint = blacklist.config == config.key() @ ErrorCode::InvalidAccount
    )]
    pub blacklist: Box<Account<'info, BlacklistFlag>>,

    // per-user limits/cooldown (must already exist; created via ensure_user_state)
    #[account(
        mut,
        seeds=[SEED_LIMITS, config.key().as_ref(), user.key().as_ref()],
        bump,
        constraint = limits.config == config.key() @ ErrorCode::InvalidAccount
    )]
    pub limits: Box<Account<'info, UserLimits>>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub token_program: Program<'info, Token>,
    pub clock: Sysvar<'info, Clock>,
}

#[derive(Accounts)]
pub struct SweepRewards<'info> {
    #[account(seeds=[SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,

    /// CHECK: PDA that owns rewards ATAs (signer for sweep)
    #[account(seeds=[SEED_REWARDS_AUTH, config.key().as_ref()], bump)]
    pub rewards_auth: UncheckedAccount<'info>,

    // rewards source must be owned by rewards_auth
    #[account(
        mut,
        constraint = tgbw_rewards_ata.owner == rewards_auth.key()
            @ ErrorCode::InvalidAccount
    )]
    pub tgbw_rewards_ata: Account<'info, TokenAccount>,

    // destination
    #[account(mut)]
    pub dest_tgbw_ata: Account<'info, TokenAccount>,

    pub authority: Signer<'info>,
    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
pub struct EnsureUserState<'info> {
    #[account(seeds=[SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,

    // Create or load per-user accounts (kept as init_if_needed here, so this ix stays tiny)
    #[account(
        init_if_needed,
        payer = user,
        seeds = [SEED_BLACKLIST, config.key().as_ref(), user.key().as_ref()],
        bump,
        space = 8 + 32 + 32 + 1 + 1 + 6
    )]
    pub blacklist: Account<'info, BlacklistFlag>,

    #[account(
        init_if_needed,
        payer = user,
        seeds=[SEED_LIMITS, config.key().as_ref(), user.key().as_ref()],
        bump,
        space = 8 + 32 + 32 + 8 + 8 + 1 + 23
    )]
    pub limits: Account<'info, UserLimits>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub system_program: Program<'info, System>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
pub struct EnsureUserStateServerPaid<'info> {
    #[account(seeds=[SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,

    /// CHECK: user being initialized; does NOT sign
    pub target: UncheckedAccount<'info>,

    #[account(
        init_if_needed,
        payer = authority,
        seeds = [SEED_BLACKLIST, config.key().as_ref(), target.key().as_ref()],
        bump,
        space = 8 + 32 + 32 + 1 + 1 + 6
    )]
    pub blacklist: Account<'info, BlacklistFlag>,

    #[account(
        init_if_needed,
        payer = authority,
        seeds=[SEED_LIMITS, config.key().as_ref(), target.key().as_ref()],
        bump,
        space = 8 + 32 + 32 + 8 + 8 + 1 + 23
    )]
    pub limits: Account<'info, UserLimits>,

    #[account(mut)]
    pub authority: Signer<'info>, // server/owner signer pays rent

    pub system_program: Program<'info, System>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
pub struct SetBlacklist<'info> {
    #[account(seeds=[SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,
    #[account(mut)]
    pub authority: Signer<'info>,
    /// CHECK: user being toggled
    pub target: UncheckedAccount<'info>,
    #[account(
        init_if_needed,
        payer = authority,
        seeds = [SEED_BLACKLIST, config.key().as_ref(), target.key().as_ref()],
        bump,
        space = 8 + 32 + 32 + 1 + 1 + 6
    )]
    pub flag: Account<'info, BlacklistFlag>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct ModifyOwners<'info> {
    #[account(mut, seeds=[SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,
    pub authority: Signer<'info>,
}


#[derive(Accounts)]
pub struct SetPaused<'info> {
    #[account(mut, seeds=[SEED_CONFIG], bump = config.bump_config)]
    pub config: Account<'info, Config>,
    pub authority: Signer<'info>,
}

// Accounts for migration that DO NOT deserialize the old config
#[derive(Accounts)]
pub struct MigrateConfig<'info> {
    /// CHECK: raw config PDA; address verified by seeds/bump and we only resize/write bytes.
    #[account(mut, seeds = [SEED_CONFIG], bump)]
    pub config_ai: UncheckedAccount<'info>,
    
     /// CHECK: vault PDA derived from `config_ai`; used only for bump sanity, no data reads/writes.
    #[account(seeds = [SEED_VAULT_AUTH, config_ai.key().as_ref()], bump)]
    pub vault_auth: UncheckedAccount<'info>,

    pub tgbw_mint: Account<'info, Mint>,
    pub tiger_mint: Account<'info, Mint>, // read-only

    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

// ──────────────────────────────────────────────────────────────────────────────
#[event]
pub struct Initialized {
    pub first_owner: Pubkey,   // was: authority
    pub tgbw_mint: Pubkey,
    pub tiger_mint: Pubkey,
}
#[event]
pub struct ParamsUpdated {
    pub rate_num: u64, pub rate_den: u64,
    pub redeem_fee_bps_total: u16, pub redeem_fee_bps_burn: u16, pub redeem_fee_bps_rewards: u16,
    pub paused: bool
}
#[event] pub struct BoughtTiger { pub user: Pubkey, pub tgbw_in: u64, pub tiger_out: u64 }
#[event] pub struct RedeemedTgbw { pub user: Pubkey, pub tiger_in: u64, pub tgbw_out_net: u64, pub fee_burn: u64, pub fee_rewards: u64 }
#[event] pub struct ClaimedTiger { pub user: Pubkey, pub tiger_out: u64 }
#[event] pub struct OwnerAdded { pub owner: Pubkey }
#[event] pub struct OwnerRemoved { pub owner: Pubkey }
#[event] pub struct ConfigMigrated { pub new_len: u32 }
#[event]
pub struct SyncedTiger {
    pub user: Pubkey,
    pub event_hash: [u8; 32],
    pub delta: i64,
}

// ──────────────────────────────────────────────────────────────────────────────
// HELPERS & ERRORS
// ──────────────────────────────────────────────────────────────────────────────
fn is_owner(cfg: &Account<Config>, who: &Pubkey) -> bool {
    let n = cfg.owners_len as usize;
    cfg.owners[..n].iter().any(|k| k == who)
}

fn assert_owner(cfg: &Account<Config>, who: &Pubkey) -> Result<()> {
    require!(is_owner(cfg, who), ErrorCode::NotOwner);
    Ok(())
}

fn add_owner_in_cfg(cfg: &mut Account<Config>, new_owner: Pubkey) -> Result<()> {
    require!(!is_owner(cfg, &new_owner), ErrorCode::AlreadyOwner);
    let n = cfg.owners_len as usize;
    require!(n < OWNERS_MAX, ErrorCode::OwnersFull);
    cfg.owners[n] = new_owner;
    cfg.owners_len = (n as u8) + 1;
    Ok(())
}

fn remove_owner_in_cfg(cfg: &mut Account<Config>, old_owner: Pubkey) -> Result<()> {
    let n = cfg.owners_len as usize;
    let mut idx = None;
    for i in 0..n {
        if cfg.owners[i] == old_owner {
            idx = Some(i);
            break;
        }
    }
    require!(idx.is_some(), ErrorCode::NotOwner);
    let i = idx.unwrap();

    for j in i..(n - 1) {
        cfg.owners[j] = cfg.owners[j + 1];
    }
    cfg.owners[n - 1] = Pubkey::default();
    cfg.owners_len = (n as u8) - 1;

    require!(cfg.owners_len >= 1, ErrorCode::MustKeepOneOwner);
    Ok(())
}
// NOTE: Integer division floors (rounds down). This is intentional.
fn compute_tiger_out(
    tgbw_amount: u64,
    tgbw_dec: u8, tiger_dec: u8,
    rate_num: u64, rate_den: u64
) -> Result<u64> {
    // tiger = tgbw * rate_num * 10^tiger_dec / (rate_den * 10^tgbw_dec)
    require!(rate_den > 0, ErrorCode::BadRate);
    require!(rate_num > 0, ErrorCode::BadRate);

    let pow_tiger = ten_pow(tiger_dec)?;
    let pow_tgbw = ten_pow(tgbw_dec)?;
    let num = (tgbw_amount as u128) * (rate_num as u128) * (pow_tiger as u128);
    let den = (rate_den as u128) * (pow_tgbw as u128);
    Ok(u64::try_from(num.checked_div(den).ok_or(ErrorCode::DivisionByZero)?).map_err(|_| ErrorCode::Overflow)?)
}
// NOTE: Integer division floors (rounds down). This is intentional.
fn compute_tgbw_out(
    tiger_amount: u64,
    tgbw_dec: u8, tiger_dec: u8,
    rate_num: u64, rate_den: u64
) -> Result<u64> {
    // inverse of above:
    // tgbw = tiger * rate_den * 10^tgbw_dec / (rate_num * 10^tiger_dec)
    require!(rate_den > 0, ErrorCode::BadRate);
    require!(rate_num > 0, ErrorCode::BadRate);

    let pow_tiger = ten_pow(tiger_dec)?;
    let pow_tgbw = ten_pow(tgbw_dec)?;
    let num = (tiger_amount as u128) * (rate_den as u128) * (pow_tgbw as u128);
    let den = (rate_num as u128) * (pow_tiger as u128);
    Ok(u64::try_from(num.checked_div(den).ok_or(ErrorCode::DivisionByZero)?).map_err(|_| ErrorCode::Overflow)?)
}

fn ten_pow(d: u8) -> Result<u64> {
    let mut v: u128 = 1;
    for _ in 0..d { v = v.checked_mul(10).ok_or(ErrorCode::Overflow)?; }
    Ok(u64::try_from(v).map_err(|_| ErrorCode::Overflow)?)
}

#[error_code]
pub enum ErrorCode {
    #[msg("Paused")] Paused,
    #[msg("Zero amount")] ZeroAmount,
    #[msg("Bad basis points")] BadBps,
    #[msg("Bad fee split")] BadBpsSplit,
    #[msg("Bad rate")] BadRate,
    #[msg("Overflow")] Overflow,
    #[msg("Division by zero")] DivisionByZero,

    // --- NEW: clearer auth/cap failures ---
    #[msg("User is blacklisted")] Blacklisted,
    #[msg("Cooldown not satisfied")] Cooldown,
    #[msg("Per-transaction cap exceeded")] PerTxCapExceeded,
    #[msg("Per-wallet cap exceeded")] PerWalletCapExceeded,
    #[msg("Invalid account constraint")] InvalidAccount, // optional catch-all for wrong mints/owners

    // keep Unauthorized if you still want a generic one (optional)
    #[msg("Unauthorized")] Unauthorized,

    #[msg("Tiger mint authority must be vault PDA")] WrongMintAuthority,
    #[msg("Tiger mint missing authority")] MissingMintAuthority,
     #[msg("Tiger mint freeze authority must be vault PDA")] WrongFreezeAuthority,

    #[msg("Owners list full")] OwnersFull,
    #[msg("Already an owner")] AlreadyOwner,
    #[msg("Not an owner")] NotOwner,
    #[msg("At least one owner required")] MustKeepOneOwner,

    #[msg("Missing delegate approval for vault PDA")] MissingDelegate,
    #[msg("Delegated allowance is insufficient")] InsufficientDelegatedAllowance,
}