# Wallet & Settlement Flow

This document explains how TigerLinkz handles wallet interaction and value settlement.

---

## 🔄 High-Level Flow

1. Player performs gameplay actions
2. Rewards accumulate as **Tiger (off-chain)**
3. Player initiates a conversion or transaction
4. Backend validates request and constructs a transaction
5. Transaction is sent to client
6. User approves via wallet
7. Transaction executes on Solana

---

## 🔐 Wallet Interaction

TigerLinkz is fully non-custodial:

- Wallets are connected client-side (e.g., Phantom)
- Transactions are never signed server-side
- Users must explicitly approve all transactions

The frontend uses:
- `signTransaction` (client-side)

No hidden signing occurs.

---

## ⚙️ Transaction Construction

The backend:

- Validates gameplay state and eligibility
- Applies conversion rules (e.g., 1000 Tiger → 1 TGBW)
- Constructs a Solana transaction
- Serializes and returns it to the client

The backend does NOT:
- Sign transactions
- Hold private keys
- Execute transactions without user approval

---

## 🔄 Sync Mechanism

TigerLinkz uses a **sync process** to reconcile off-chain and on-chain value.

Inputs include:
- Player identity
- Game event data
- Reward deltas (Tiger)

The backend:
- Validates data integrity
- Applies deterministic conversion rules
- Produces a transaction only when conditions are met

---

## 🚫 What We Do NOT Do

- ❌ No automatic wallet transactions
- ❌ No background signing
- ❌ No custodial key handling
- ❌ No hidden instructions
- ❌ No arbitrary reward assignment

---

## 🧠 Deterministic Settlement

All settlement follows predefined rules:

- No manual intervention
- No discretionary overrides
- No post-hoc adjustments

As defined in the system design:

> Settlement is enforced mechanically based on observable outcomes.  [oai_citation:1‡TigerLinkz_Whitepaper_Full.pdf](sediment://file_00000000f3d871fd996ba93e281f0422)

---

## 🔒 User Control

At all times:

- Users retain full custody of assets
- Users approve every transaction
- Wallet UI displays transaction details before execution

---

## ✅ Summary

TigerLinkz separates:

- Gameplay → off-chain
- Settlement → on-chain

and connects them through a validated, rule-based sync mechanism.
