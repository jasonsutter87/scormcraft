//! The packs that ship with SCORMCraft, from `packs/<id>/` in this crate.

use std::collections::BTreeMap;

use crate::archive::{Package, PackError};

include!(concat!(env!("OUT_DIR"), "/builtin.rs"));

/// The built-in packs, each read and checked like an imported one. A pack
/// that fails its checks is reported rather than dropped, so a broken pack
/// shows up in tests instead of silently going missing.
pub fn packages() -> Vec<Result<Package, (String, PackError)>> {
    PACKS
        .iter()
        .map(|(id, files)| {
            let files: BTreeMap<String, Vec<u8>> = files.iter().map(|(p, b)| ((*p).to_owned(), b.to_vec())).collect();
            Package::from_files(files).map_err(|e| ((*id).to_owned(), e))
        })
        .collect()
}
