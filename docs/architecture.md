# Architecture Overview

TigerLinkz uses a layered architecture that separates gameplay, game-state storage, validation, and on-chain settlement.

This separation is intentional:
- gameplay remains fast and flexible off-chain
- value settlement remains controlled and transparent on-chain
- users retain wallet control at all times

---

## 🧱 Core System Layers

### 1. Unity WebGL Client

The Unity WebGL client is the main player-facing application.

Responsibilities:
- gameplay
- UI and player interaction
- wallet connection
- initiating sync or blockchain-related actions

The client does not hold backend secrets and does not settle value directly.

---

### 2. Firebase / Firestore

Firebase is used as the off-chain gameplay data layer.

Responsibilities include:
- player data
- character ownership / selection
- match-related state
- progression and reward tracking
- other gameplay records

Examples include collections for character data, users, and match/game records.

Firebase is **not** the blockchain settlement layer and does **not** sign or execute wallet transactions.

---

### 3. Backend Validation & Sync Service

The backend acts as the controlled bridge between off-chain gameplay state and on-chain settlement.

Responsibilities:
- validate sync/conversion requests
- enforce deterministic conversion rules
- construct Solana transactions
- serialize transactions for client-side wallet approval
- apply rule-based settlement logic

The backend does **not**:
- custody user wallets
- hold user private keys
- sign user transactions on their behalf

A key role of this layer is reconciling off-chain earned value with on-chain token actions under fixed rules.

---

### 4. Solana Settlement Layer

Solana is the final execution and settlement layer.

Responsibilities:
- execute approved transactions
- enforce on-chain program rules
- transfer or settle on-chain value
- provide transparent finality

This is where the TigerLinkz on-chain token logic lives.

---

## 💰 Value Model

TigerLinkz uses two linked but distinct value systems.

### Off-chain: Tiger
Tiger is the in-game reward/balance layer tracked through gameplay systems.

It is used for:
- earned rewards
- progression-linked value
- game-side accounting before blockchain settlement

### On-chain: TGBW / TigerLinkz token
The backend variable name may still use `TGBW`, while the project branding now refers to TigerLinkz.

This token is the on-chain settlement/value-transfer layer on Solana.

### Conversion Rule
A backend-enforced sync/conversion rule connects the two systems:

> **1000 Tiger = 1 TGBW**

This conversion is not treated as uncontrolled gameplay-side token issuance. It is validated and processed through the backend before any wallet-approved on-chain action occurs.

---

## 🔄 End-to-End Flow

### Standard system flow

1. Player plays the game in Unity
2. Gameplay state and rewards are stored off-chain in Firebase
3. Player initiates an action involving value settlement or conversion
4. Backend validates the request and checks rule eligibility
5. Backend applies the conversion/sync rules
6. Backend constructs a Solana transaction
7. Transaction is returned to the client
8. User reviews and signs with wallet
9. Solana executes settlement on-chain

---

## 🔐 Security Model

TigerLinkz is designed to reduce trust assumptions by separating concerns.

### Security principles
- users control wallet approval
- backend validates but does not custody
- gameplay data is off-chain
- settlement logic is rule-based
- no discretionary reward assignment
- no hidden transaction execution

This architecture supports the whitepaper’s design goal of deterministic, mechanically enforced settlement rather than operator discretion.  [oai_citation:0‡TigerLinkz_Whitepaper_Full.pdf](sediment://file_00000000f3d871fd996ba93e281f0422)

---

## 🎯 Why this architecture exists

This design provides:

- **Fast gameplay**
  - because game state does not need to wait on-chain every action

- **Controlled settlement**
  - because on-chain value transfer happens only through validated flows

- **User safety**
  - because wallets approve all blockchain actions client-side

- **Deterministic enforcement**
  - because outcome and settlement rules are predefined, not manually decided

This matches the TigerLinkz whitepaper emphasis on deterministic game states, predefined settlement logic, and bounded trust.  [oai_citation:1‡TigerLinkz_Whitepaper_Full.pdf](sediment://file_00000000f3d871fd996ba93e281f0422)  [oai_citation:2‡TigerLinkz_Whitepaper_Full.pdf](sediment://file_00000000f3d871fd996ba93e281f0422)

---

## ✅ Summary

TigerLinkz separates the system into four layers:

- **Unity** for gameplay
- **Firebase** for off-chain game state
- **Backend** for validation and sync
- **Solana** for final settlement

This keeps the game responsive while ensuring that value transfer follows fixed, transparent rules.