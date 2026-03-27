# TigerLinkz

TigerLinkz is a skill-based Match-3 PvP game built on Solana with a deterministic, non-custodial settlement layer.

The system separates gameplay from value settlement:
- Gameplay and progression are tracked off-chain
- Settlement and value transfer are enforced through predefined rules and user-approved blockchain transactions

---

## 🎮 Overview

Players compete in skill-based Match-3 contests where outcomes are determined purely by gameplay performance.

TigerLinkz follows a deterministic model:
- No discretionary outcome changes
- No manual reward assignment
- No operator-controlled settlement

All outcomes are derived from verifiable game states.

---

## ✅ Key Guarantees

- Users retain full custody of their wallets at all times
- All blockchain transactions require explicit user approval
- No private keys are stored or accessed by backend systems
- Gameplay does not directly trigger on-chain execution
- Settlement follows predefined, deterministic rules

---

## 🧱 System Architecture

TigerLinkz uses a layered architecture:

### Unity WebGL Client
- Gameplay, UI, and player interaction
- Wallet connection (e.g., Phantom)
- Initiates sync and transaction requests

### Firebase (Firestore)
- Stores off-chain gameplay data:
  - player data
  - character ownership
  - match state
  - progression and rewards
- Does **not** handle blockchain transactions or wallet signing

### Backend Service
- Validates gameplay-derived requests
- Enforces deterministic rules
- Applies sync and conversion logic
- Constructs Solana transactions
- Returns serialized transactions to the client

### Solana Blockchain
- Executes transactions
- Enforces on-chain logic
- Provides final settlement

---

## 🔍 Trust Boundaries

TigerLinkz separates responsibilities across system components:

- **Client (Unity)**  
  Trusted for user interaction only  
  Not trusted for enforcing value or rules

- **Firebase (Off-chain data)**  
  Stores gameplay state  
  Not trusted for settlement or token logic

- **Backend Service**  
  Validates rules and constructs transactions  
  Does not custody funds or sign transactions

- **Solana Blockchain**  
  Final source of truth for settlement and token state
  
---

## 💰 Value Model

TigerLinkz uses two linked value systems:

### Tiger (Off-chain)
- Earned through gameplay
- Stored in Firebase (Firestore)
- Represents in-game progression and rewards

### TigerLinkz Token (on-chain)
- On-chain token on Solana
- Used for settlement and premium gameplay

Internally, the backend may reference this token using legacy variable names (e.g., `TGBW`), while the user-facing name is TigerLinkz.

---

## 🔄 Sync & Conversion Model

TigerLinkz uses a **rule-based sync mechanism** to connect gameplay and blockchain settlement.

- Gameplay rewards accumulate as **Tiger (off-chain)**
- Players may initiate conversion or settlement actions
- The backend validates eligibility and applies rules
- A transaction is constructed and sent to the client
- The user approves via wallet before execution

### Conversion Rule

> **1000 Tiger = 1 TGBW (Tigerlinkz)**

Important properties:
- No automatic token minting directly from gameplay
- No client-side control over blockchain execution
- All conversions require backend validation and user approval

---

## 🔐 Wallet & Transaction Model

TigerLinkz is fully non-custodial:

- Wallets connect client-side (e.g., Phantom)
- Transactions are constructed by the backend
- Transactions are signed by the user wallet
- No private keys are stored or accessed by the backend

The frontend uses standard wallet adapter flows such as:
- `signTransaction`

No hidden or automatic signing occurs.

---

## 🔄 Transaction Flow

1. Player performs gameplay actions
2. Rewards are recorded as Tiger (off-chain)
3. Player initiates a sync or transaction
4. Backend validates gameplay state and rules
5. Backend constructs a transaction
6. Transaction is returned to the client
7. User reviews and signs via wallet
8. Transaction is submitted to Solana
9. Settlement occurs on-chain

---

## 🔄 System Flow Diagram

```mermaid
flowchart LR
    A[Unity Client] --> B[Firebase]
    A --> C[Backend]
    C --> D[Solana]
    A -->|signTransaction| D
```

---

## 🛡️ Security Principles

- Non-custodial wallet interaction
- Explicit user approval for all transactions
- Backend validation before any on-chain action
- No hidden instructions or background execution
- Separation between gameplay and settlement
- Deterministic, rule-based outcome enforcement

---

## 🧠 Design Philosophy

TigerLinkz is designed to minimize trust assumptions by enforcing outcomes mechanically rather than through operator discretion.

As described in the whitepaper:

> Outcomes are resolved mechanically according to predefined rules, not subjective arbitration.  
> — TigerLinkz Whitepaper

The system emphasizes:
- deterministic outcomes
- predefined settlement logic
- bounded risk
- transparency

---

## 📄 Whitepaper

The TigerLinkz system design and philosophy are described in more detail in the official whitepaper:

- [TigerLinkz Whitepaper](docs/whitepaper/tigerlinkz-whitepaper.pdf)

---

## 🧾 Notes for Reviewers

- Gameplay data is intentionally stored off-chain for performance
- Backend logic validates and enforces conversion rules before any on-chain action
- Wallet interactions follow standard Solana wallet adapter patterns
- No hidden or automatic transactions are executed
- Additional backend details can be provided upon request

---

## 📌 Notes

- Backend implementation is private to prevent abuse and exploitation
- Gameplay data is stored off-chain for performance and flexibility
- On-chain interactions remain transparent and user-controlled
- Additional technical details available upon request