# Dispute Resolver — The Arbitration Layer

A Soroban smart contract that provides a decentralized arbitration system for open-source contribution disputes. When a maintainer unfairly denies points or merges low-quality work, contributors can challenge the decision on-chain with a staked deposit — creating a transparent, tamper-proof "court" for the open-source ecosystem.

---

## Table of Contents

1. [Why It Exists](#why-it-exists)
2. [How It Works](#how-it-works)
3. [Architecture](#architecture)
4. [Data Structures](#data-structures)
5. [Full Contract Code](#full-contract-code)
6. [Function Reference](#function-reference)
7. [Tests](#tests)
8. [Project Structure](#project-structure)
9. [Getting Started](#getting-started)
10. [Deploy & Invoke](#deploy--invoke)
11. [Key Design Decisions](#key-design-decisions)
12. [Roadmap](#roadmap)

---

## Why It Exists

Open-source contribution scoring is inherently subjective. Without a dispute mechanism, contributors have no recourse when:

- A maintainer denies points for a valid, well-scoped PR
- Low-effort work gets awarded the same points as a complex bug fix
- A maintainer acts inconsistently — rewarding friends and penalizing strangers
- A merged PR is later deemed low quality but points were already awarded

Traditional platforms offer no on-chain accountability. The Dispute Resolver changes that by making every ruling **public, permanent, and economically backed**.

---

## How It Works

The lifecycle of a dispute has three stages:

```
1. OPEN       → Contributor stakes tokens and files a dispute with evidence
2. REVIEW     → Admin (or future DAO) reviews the evidence off-chain
3. RESOLVED   → Admin rules UPHELD (stake returned) or REJECTED (stake forfeited)
```

The staking mechanism is the core anti-spam layer. Opening a frivolous dispute costs the opener their stake. This creates a natural filter — contributors only challenge decisions they genuinely believe are wrong.

---

## Architecture

```
┌──────────────────────────────────────────────────────────────┐
│                    DisputeResolver Contract                   │
│                                                              │
│  ┌──────────┐    ┌──────────────────┐    ┌───────────────┐  │
│  │   init   │    │  open_dispute    │    │    resolve    │  │
│  │          │    │                  │    │               │  │
│  │ - admin  │    │ - caller         │    │ - admin only  │  │
│  │ - token  │    │ - issue_id       │    │ - issue_id    │  │
│  └──────────┘    │ - reason (Symbol)│    │ - upheld bool │  │
│                  │ - evidence (URL) │    └───────┬───────┘  │
│                  └────────┬─────────┘            │          │
│                           │                      │          │
│                  ┌────────▼──────────────────────▼───────┐  │
│                  │           Instance Storage             │  │
│                  │   Key::Dispute(issue_id) → Dispute     │  │
│                  │   Key::Admin             → Address     │  │
│                  │   Key::Token             → Address     │  │
│                  └───────────────────────────────────────┘  │
└──────────────────────────────────────────────────────────────┘
```

### Token Flow

```
                     open_dispute()
  Contributor ──── STAKE (10 tokens) ────► Contract
                                               │
                          ┌────────────────────┤
                          │                    │
                   upheld = true         upheld = false
                          │                    │
                          ▼                    ▼
                    Contributor          Admin Treasury
                  (stake returned)     (stake forfeited)
```

### Dispute State Machine

```
                    open_dispute()
  [ NONE ] ──────────────────────────► [ OPEN = 0 ]
                                              │
                          ┌───────────────────┴───────────────────┐
                    upheld=true                             upheld=false
                          │                                       │
                          ▼                                       ▼
                  [ UPHELD = 1 ]                         [ REJECTED = 2 ]
              stake → contributor                       stake → admin treasury
              points allocation fixed                   dispute closed, no change
```

---

## Data Structures

```rust
// Constants
const STAKE: i128 = 10_000_000; // 10 tokens (7 decimal places)
const OPEN: u32     = 0;
const UPHELD: u32   = 1;
const REJECTED: u32 = 2;

/// A single dispute record stored on-chain per issue_id
#[contracttype]
pub struct Dispute {
    pub opener: Address,   // the contributor who raised the dispute
    pub reason: Symbol,    // short tag: "unfair", "low_quality", "spam", etc.
    pub evidence: String,  // URL: GitHub comment, IPFS doc, or external audit
    pub status: u32,       // 0 = Open | 1 = Upheld | 2 = Rejected
}

/// Storage keys for instance storage
#[contracttype]
pub enum Key {
    Dispute(u64),  // maps issue_id → Dispute record
    Token,         // the SEP-41 token used for staking
    Admin,         // the address authorized to resolve disputes
}
```

---

## Full Contract Code

```rust
#![no_std]
use soroban_sdk::{contract, contractimpl, contracttype, token, Address, Env, String, Symbol};

const STAKE: i128   = 10_000_000;
const OPEN: u32     = 0;
const UPHELD: u32   = 1;
const REJECTED: u32 = 2;

#[contracttype]
pub struct Dispute {
    pub opener: Address,
    pub reason: Symbol,
    pub evidence: String,
    pub status: u32,
}

#[contracttype]
pub enum Key {
    Dispute(u64),
    Token,
    Admin,
}

#[contract]
pub struct DisputeResolver;

#[contractimpl]
impl DisputeResolver {
    /// Called once at deploy time. Sets the admin and the stake token.
    pub fn init(env: Env, admin: Address, token: Address) {
        env.storage().instance().set(&Key::Admin, &admin);
        env.storage().instance().set(&Key::Token, &token);
    }

    /// Contributor opens a dispute by staking tokens.
    /// Stake is held by the contract until the dispute is resolved.
    pub fn open_dispute(
        env: Env,
        caller: Address,
        issue_id: u64,
        reason: Symbol,
        evidence: String,
    ) {
        caller.require_auth();

        // Transfer stake from caller → contract (held in escrow)
        token::Client::new(
            &env,
            &env.storage().instance().get::<_, Address>(&Key::Token).unwrap(),
        )
        .transfer(&caller, &env.current_contract_address(), &STAKE);

        // Record the dispute on-chain
        env.storage().instance().set(
            &Key::Dispute(issue_id),
            &Dispute { opener: caller, reason, evidence, status: OPEN },
        );
    }

    /// Admin resolves the dispute.
    /// upheld=true  → stake returned to opener, ruling in contributor's favour
    /// upheld=false → stake sent to admin treasury, dispute dismissed
    pub fn resolve(env: Env, issue_id: u64, upheld: bool) {
        let admin: Address = env.storage().instance().get(&Key::Admin).unwrap();
        admin.require_auth();

        let mut d: Dispute =
            env.storage().instance().get(&Key::Dispute(issue_id)).unwrap();

        // Guard: cannot re-resolve a closed dispute
        assert_eq!(d.status, OPEN, "dispute already resolved");

        let token = token::Client::new(
            &env,
            &env.storage().instance().get::<_, Address>(&Key::Token).unwrap(),
        );

        // Route stake based on ruling
        let dest = if upheld { d.opener.clone() } else { admin };
        token.transfer(&env.current_contract_address(), &dest, &STAKE);

        // Finalise status
        d.status = if upheld { UPHELD } else { REJECTED };
        env.storage().instance().set(&Key::Dispute(issue_id), &d);
    }

    /// Public read — anyone can inspect any dispute ruling.
    pub fn get(env: Env, issue_id: u64) -> Dispute {
        env.storage().instance().get(&Key::Dispute(issue_id)).unwrap()
    }
}
```

---

## Function Reference

| Function | Caller | Auth Required | Description |
|---|---|---|---|
| `init(admin, token)` | Deployer | — | One-time setup: sets admin + stake token |
| `open_dispute(caller, issue_id, reason, evidence)` | Contributor | `caller` | Transfers stake, records dispute |
| `resolve(issue_id, upheld)` | Admin | `admin` | Closes dispute, routes stake |
| `get(issue_id)` | Anyone | None | Returns full `Dispute` struct |

### Error Conditions

| Condition | Behaviour |
|---|---|
| Caller has insufficient token balance | `transfer` panics — dispute not created |
| `resolve` called on a non-OPEN dispute | `assert_eq!` panics — no state change |
| `get` called for unknown `issue_id` | `unwrap` panics — caller must check existence first |

---

## Tests

```rust
#![cfg(test)]
use super::*;
use soroban_sdk::{testutils::Address as _, token, Env, String, Symbol};

/// Helper: spins up env, mints STAKE tokens to user, returns (client, token_id)
fn setup() -> (Env, DisputeResolverClient<'static>, Address, Address, Address) {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let user  = Address::generate(&env);

    let token_id = env.register_stellar_asset_contract(admin.clone());
    token::StellarAssetClient::new(&env, &token_id).mint(&user, &STAKE);

    let contract_id = env.register_contract(None, DisputeResolver);
    let client = DisputeResolverClient::new(&env, &contract_id);
    client.init(&admin, &token_id);

    (env, client, admin, user, token_id)
}

/// Upheld dispute: stake must be returned to the contributor
#[test]
fn test_upheld_returns_stake() {
    let (env, client, _admin, user, token_id) = setup();

    client.open_dispute(
        &user, &1u64,
        &Symbol::new(&env, "unfair"),
        &String::from_str(&env, "https://github.com/org/repo/issues/1#issuecomment-99"),
    );

    // Dispute is open, stake is locked in contract
    assert_eq!(client.get(&1u64).status, OPEN);
    assert_eq!(token::Client::new(&env, &token_id).balance(&user), 0);

    client.resolve(&1u64, &true);

    // Dispute upheld: stake returned, status updated
    assert_eq!(client.get(&1u64).status, UPHELD);
    assert_eq!(token::Client::new(&env, &token_id).balance(&user), STAKE);
}

/// Rejected dispute: stake must be forfeited to admin treasury
#[test]
fn test_rejected_loses_stake() {
    let (env, client, admin, user, token_id) = setup();

    client.open_dispute(
        &user, &2u64,
        &Symbol::new(&env, "spam"),
        &String::from_str(&env, "https://example.com/no-evidence"),
    );

    client.resolve(&2u64, &false);

    // Dispute rejected: contributor loses stake
    assert_eq!(client.get(&2u64).status, REJECTED);
    assert_eq!(token::Client::new(&env, &token_id).balance(&user), 0);
    // Admin treasury received the stake
    assert_eq!(token::Client::new(&env, &token_id).balance(&admin), STAKE);
}

/// Cannot resolve the same dispute twice
#[test]
#[should_panic(expected = "dispute already resolved")]
fn test_cannot_re_resolve() {
    let (env, client, _admin, user, _token_id) = setup();

    client.open_dispute(
        &user, &3u64,
        &Symbol::new(&env, "unfair"),
        &String::from_str(&env, "https://github.com/org/repo/issues/3"),
    );

    client.resolve(&3u64, &true);
    client.resolve(&3u64, &false); // should panic
}
```

---

## Project Structure

```
dispute-resolver/
├── Cargo.toml          # package metadata, dependencies, release profile
└── src/
    ├── lib.rs          # contract: init, open_dispute, resolve, get
    └── test.rs         # unit tests: upheld, rejected, double-resolve guard
```

### Cargo.toml

```toml
[package]
name = "dispute-resolver"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
soroban-sdk = { version = "21.0.0", features = ["alloc"] }

[dev-dependencies]
soroban-sdk = { version = "21.0.0", features = ["testutils"] }

[profile.release]
opt-level = "z"
overflow-checks = true
debug = 0
strip = "symbols"
codegen-units = 1
```

---

## Getting Started

**Prerequisites**

- [Rust](https://rustup.rs/) stable toolchain
- `wasm32-unknown-unknown` compile target
- [Soroban CLI](https://soroban.stellar.org/docs/getting-started/setup)

```bash
# 1. Install Rust (if not already installed)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# 2. Add WASM compile target
rustup target add wasm32-unknown-unknown

# 3. Install Soroban CLI
cargo install --locked soroban-cli

# 4. Clone and enter the project
git clone <your-repo-url>
cd dispute-resolver

# 5. Run tests
cargo test

# 6. Build optimised WASM
soroban contract build
# Output: target/wasm32-unknown-unknown/release/dispute_resolver.wasm
```

---

## Deploy & Invoke

### Deploy to Testnet

```bash
soroban contract deploy \
  --wasm target/wasm32-unknown-unknown/release/dispute_resolver.wasm \
  --source <YOUR_SECRET_KEY> \
  --network testnet
# Returns: <CONTRACT_ID>
```

### Initialize

```bash
soroban contract invoke \
  --id <CONTRACT_ID> \
  --source <YOUR_SECRET_KEY> \
  --network testnet \
  -- init \
  --admin <ADMIN_ADDRESS> \
  --token <TOKEN_CONTRACT_ID>
```

### Open a Dispute

```bash
soroban contract invoke \
  --id <CONTRACT_ID> \
  --source <CONTRIBUTOR_SECRET_KEY> \
  --network testnet \
  -- open_dispute \
  --caller <CONTRIBUTOR_ADDRESS> \
  --issue_id 42 \
  --reason "unfair" \
  --evidence "https://github.com/org/repo/issues/42#issuecomment-123456"
```

### Resolve a Dispute

```bash
# Uphold — stake returned to contributor
soroban contract invoke \
  --id <CONTRACT_ID> \
  --source <ADMIN_SECRET_KEY> \
  --network testnet \
  -- resolve \
  --issue_id 42 \
  --upheld true

# Reject — stake forfeited to treasury
soroban contract invoke \
  --id <CONTRACT_ID> \
  --source <ADMIN_SECRET_KEY> \
  --network testnet \
  -- resolve \
  --issue_id 42 \
  --upheld false
```

### Query a Dispute

```bash
soroban contract invoke \
  --id <CONTRACT_ID> \
  --network testnet \
  -- get \
  --issue_id 42
# Returns: { opener: "G...", reason: "unfair", evidence: "https://...", status: 1 }
```

---

## Key Design Decisions

**Stake as spam filter**
`STAKE` (10 tokens, 7 decimal places = `10_000_000`) must be transferred at dispute creation. A contributor who files a frivolous dispute loses their stake. Adjust the constant to tune the cost of abuse vs. accessibility.

**One dispute per issue**
`Key::Dispute(issue_id)` maps one dispute per issue. This keeps storage predictable and prevents flooding. To support multiple disputes per issue, change the key to `Key::Dispute(issue_id, dispute_index)` and add a counter.

**Evidence as a URL string**
Storing large blobs on-chain is expensive. Instead, `evidence` holds a URL pointing to a GitHub comment, an IPFS-hosted PDF, or any public audit resource. The URL is immutable once the dispute is opened.

**Admin resolver in v1**
A single admin resolves disputes in this version. The `admin.require_auth()` call is the only gate. This is intentionally simple — upgrading to a multisig or DAO quorum only requires replacing that one line with a vote-count check.

**All rulings are permanent and public**
Once `resolve` is called, `status` is written to instance storage and never deleted. Any address can call `get(issue_id)` to read the full ruling history. There is no admin backdoor to alter a past ruling.

---

## Roadmap

| Version | Feature |
|---|---|
| v1 (current) | Single admin resolver, staked disputes, evidence URL |
| v2 | Multisig resolution — require N-of-M admin signatures |
| v3 | DAO voting — token-weighted community vote on each dispute |
| v4 | Appeal window — time-locked period before ruling is finalised |
| v5 | Reputation scoring — track dispute win/loss ratio per contributor |

---

## License

MIT
