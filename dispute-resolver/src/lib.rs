#![no_std]
use soroban_sdk::{contract, contractimpl, contracttype, token, Address, Env, String, Symbol};

const STAKE: i128 = 10_000_000;
const OPEN: u32 = 0;
const UPHELD: u32 = 1;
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
    pub fn init(env: Env, admin: Address, token: Address) {
        env.storage().instance().set(&Key::Admin, &admin);
        env.storage().instance().set(&Key::Token, &token);
    }

    pub fn open_dispute(env: Env, caller: Address, issue_id: u64, reason: Symbol, evidence: String) {
        caller.require_auth();

        token::Client::new(&env, &env.storage().instance().get::<_, Address>(&Key::Token).unwrap())
            .transfer(&caller, &env.current_contract_address(), &STAKE);

        env.storage().instance().set(
            &Key::Dispute(issue_id),
            &Dispute { opener: caller, reason, evidence, status: OPEN },
        );
    }

    pub fn resolve(env: Env, issue_id: u64, upheld: bool) {
        let admin: Address = env.storage().instance().get(&Key::Admin).unwrap();
        admin.require_auth();

        let mut d: Dispute = env.storage().instance().get(&Key::Dispute(issue_id)).unwrap();
        assert_eq!(d.status, OPEN);

        let token = token::Client::new(&env, &env.storage().instance().get::<_, Address>(&Key::Token).unwrap());
        let dest = if upheld { d.opener.clone() } else { admin };
        token.transfer(&env.current_contract_address(), &dest, &STAKE);

        d.status = if upheld { UPHELD } else { REJECTED };
        env.storage().instance().set(&Key::Dispute(issue_id), &d);
    }

    pub fn get(env: Env, issue_id: u64) -> Dispute {
        env.storage().instance().get(&Key::Dispute(issue_id)).unwrap()
    }
}

mod test;
