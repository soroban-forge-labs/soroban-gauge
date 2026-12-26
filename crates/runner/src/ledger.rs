//! Real ledger state for scenarios to start from.
//!
//! `stellar snapshot create --address C... --network mainnet` writes the
//! ledger entries of a deployed contract (its instance, code and storage)
//! from a history archive. Loading that file into the host lets a scenario
//! call the contract with the storage it really has, or deploy a new
//! contract next to the real ones it talks to.

use std::path::Path;
use std::rc::Rc;

use soroban_ledger_snapshot::LedgerSnapshot;
use soroban_sdk::testutils::SnapshotSourceInput;
use soroban_sdk::xdr::{ContractExecutable, LedgerEntryData, LedgerKey, ScAddress, ScVal};

/// A ledger snapshot, read once and shared by every scenario.
#[derive(Clone)]
pub struct Ledger(Rc<LedgerSnapshot>);

/// What a snapshot holds at a contract address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deployed {
    /// A wasm contract, with the SHA-256 of its code.
    Wasm([u8; 32]),
    /// A Stellar Asset Contract, which is built into the host and has no wasm.
    StellarAsset,
    /// Code looked up through another contract's executable reference entry.
    ExternalRef,
}

impl Ledger {
    /// Reads a snapshot written by `stellar snapshot create` (or by
    /// soroban-sdk's `to_ledger_snapshot_file`).
    pub fn read(path: &Path) -> Result<Self, String> {
        let file = std::fs::File::open(path)
            .map_err(|e| format!("reading snapshot {}: {e}", path.display()))?;
        let snapshot: LedgerSnapshot = serde_json::from_reader(std::io::BufReader::new(file))
            .map_err(|e| {
                format!(
                    "snapshot {} is not a ledger snapshot: {e} (create one with `stellar snapshot create`)",
                    path.display()
                )
            })?;
        Ok(Self::from_snapshot(snapshot))
    }

    pub fn from_snapshot(snapshot: LedgerSnapshot) -> Self {
        Self(Rc::new(snapshot))
    }

    /// Ledger sequence the snapshot was taken at.
    pub fn sequence(&self) -> u32 {
        self.0.sequence_number
    }

    /// Number of ledger entries in the snapshot.
    pub fn entries(&self) -> usize {
        self.0.ledger_entries.len()
    }

    /// The host input that starts an `Env` from this snapshot. The snapshot
    /// is shared, not copied, between scenarios.
    pub(crate) fn source(&self) -> SnapshotSourceInput {
        SnapshotSourceInput {
            source: self.0.clone(),
            ledger_info: Some(self.0.ledger_info()),
            snapshot: Some(self.0.clone()),
        }
    }

    /// Puts every snapshot entry into the host's storage, as if the contract
    /// calls so far had read them.
    ///
    /// Without this the host loads entries lazily during the measured call,
    /// and its resource metering treats an entry that was not in storage
    /// when the call started as new: no prior TTL, so any TTL extension is
    /// charged as rent for the entry's whole lifetime. Preloading gives every
    /// entry its real starting TTL, so rent is only what the call adds.
    pub(crate) fn preload(&self, env: &soroban_sdk::Env) -> Result<(), String> {
        use soroban_env_host::storage::AccessType;
        let host = env.host();
        for (key, (entry, live_until)) in &self.0.ledger_entries {
            host.setup_storage_entry(
                Rc::new(key.as_ref().clone()),
                Some((Rc::new(entry.as_ref().clone()), *live_until)),
                AccessType::ReadOnly,
            )
            .map_err(|e| format!("loading snapshot entry into the host: {e:?}"))?;
        }
        Ok(())
    }

    /// What is deployed at the contract `address` (a `C...` strkey), or
    /// `None` when the snapshot has no instance for it.
    pub fn deployed(&self, address: &str) -> Result<Option<Deployed>, String> {
        let wanted: ScAddress = address
            .parse()
            .map_err(|_| format!("`{address}` is not a valid contract address"))?;
        if !matches!(wanted, ScAddress::Contract(_)) {
            return Err(format!("`{address}` is not a contract address (C...)"));
        }
        for (key, (entry, _)) in &self.0.ledger_entries {
            let LedgerKey::ContractData(k) = key.as_ref() else {
                continue;
            };
            if k.contract != wanted || k.key != ScVal::LedgerKeyContractInstance {
                continue;
            }
            let LedgerEntryData::ContractData(data) = &entry.data else {
                continue;
            };
            let ScVal::ContractInstance(instance) = &data.val else {
                continue;
            };
            return Ok(Some(match &instance.executable {
                ContractExecutable::Wasm(hash) => Deployed::Wasm(hash.0),
                ContractExecutable::StellarAsset => Deployed::StellarAsset,
                ContractExecutable::ExternalRef(_) => Deployed::ExternalRef,
            }));
        }
        Ok(None)
    }
}

impl std::fmt::Debug for Ledger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ledger")
            .field("sequence", &self.sequence())
            .field("entries", &self.entries())
            .finish()
    }
}
