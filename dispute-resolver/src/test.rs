#![cfg(test)]
use super::*;
use soroban_sdk::{testutils::Address as _, token, Env, String, Symbol};

#[test]
fn test_upheld_returns_stake() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let user = Address::generate(&env);
    let token_id = env.register_stellar_asset_contract(admin.clone());
    token::StellarAssetClient::new(&env, &token_id).mint(&user, &STAKE);

    let c = DisputeResolverClient::new(&env, &env.register_contract(None, DisputeResolver));
    c.init(&admin, &token_id);

    c.open_dispute(&user, &1u64, &Symbol::new(&env, "unfair"), &String::from_str(&env, "https://github.com/org/repo/issues/1"));
    assert_eq!(c.get(&1u64).status, OPEN);

    c.resolve(&1u64, &true);
    assert_eq!(c.get(&1u64).status, UPHELD);
    assert_eq!(token::Client::new(&env, &token_id).balance(&user), STAKE);
}

#[test]
fn test_rejected_loses_stake() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let user = Address::generate(&env);
    let token_id = env.register_stellar_asset_contract(admin.clone());
    token::StellarAssetClient::new(&env, &token_id).mint(&user, &STAKE);

    let c = DisputeResolverClient::new(&env, &env.register_contract(None, DisputeResolver));
    c.init(&admin, &token_id);

    c.open_dispute(&user, &2u64, &Symbol::new(&env, "spam"), &String::from_str(&env, "https://example.com"));
    c.resolve(&2u64, &false);

    assert_eq!(c.get(&2u64).status, REJECTED);
    assert_eq!(token::Client::new(&env, &token_id).balance(&user), 0);
}
