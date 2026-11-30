//! `scormcraft-reset-password <email>`: give an account a new password, for
//! whoever runs the server, when its owner can't sign in. The password is
//! typed twice without being shown, and every session the account had ends.
//!
//! It opens the same database as `scormcraft-server`: `SCORMCRAFT_DB` (default
//! `scormcraft.db`) and, for a hosted database, `SCORMCRAFT_DB_TOKEN`.

use std::process::ExitCode;

use scormcraft_store::{Database, StoreError, UserStore};

#[tokio::main]
async fn main() -> ExitCode {
    scormcraft_core::compat::adopt_legacy_env();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [email] = args.as_slice() else {
        eprintln!("usage: scormcraft-reset-password <email>");
        return ExitCode::from(2);
    };
    match run(email).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run(email: &str) -> Result<(), String> {
    let db_url = std::env::var("SCORMCRAFT_DB").unwrap_or_else(|_| "scormcraft.db".into());
    let db = Database::open(&db_url, std::env::var("SCORMCRAFT_DB_TOKEN").ok()).await.map_err(|e| format!("{db_url}: {e}"))?;
    // Fail before asking for a password if there is no such account.
    match db.find_login(email).await {
        Err(StoreError::NotFound) => return Err(format!("no account has the email {email}")),
        Err(e) => return Err(e.to_string()),
        Ok(_) => {}
    }
    let first = rpassword::prompt_password("New password: ").map_err(|e| e.to_string())?;
    let again = rpassword::prompt_password("Same password again: ").map_err(|e| e.to_string())?;
    if first != again {
        return Err("the two passwords don't match; nothing was changed".into());
    }
    let hash = scormcraft_auth::hash_password(&first).map_err(|e| e.to_string())?;
    let user = db.set_password(email, &hash).await.map_err(|e| e.to_string())?;
    println!("Password changed for {}. Every device it was signed in on has been signed out.", user.email);
    Ok(())
}
