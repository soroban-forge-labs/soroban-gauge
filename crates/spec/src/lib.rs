//! The contract's interface, read from the `contractspecv0` section of its
//! wasm, and the conversion from `gauge.toml` argument values to `ScVal`.
//!
//! Nothing here runs the contract. The runner (Module 3) hands every string
//! that should become an address to an [`AddressResolver`], so this crate
//! never needs an `Env`.

mod convert;
mod skeleton;

use serde::Serialize;
use soroban_gauge_core::{GaugeError, Result};
use stellar_xdr::{
    ScAddress, ScSpecEntry, ScSpecFunctionV0, ScSpecTypeDef, ScSpecUdtEnumV0, ScSpecUdtStructV0,
    ScSpecUdtUnionV0, ScVal,
};

pub use convert::{AddressResolver, AnyAddress};
pub use skeleton::skeleton_config;

/// The parsed interface of one contract.
#[derive(Debug, Clone)]
pub struct ContractSpec {
    entries: Vec<ScSpecEntry>,
}

/// One function parameter, for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Param {
    pub name: String,
    pub type_name: String,
}

/// One exported function, for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Function {
    pub name: String,
    pub params: Vec<Param>,
    pub returns: Option<String>,
    pub doc: String,
}

impl ContractSpec {
    /// Reads the spec embedded in `wasm`.
    pub fn from_wasm(wasm: &[u8]) -> Result<Self> {
        if has_valid_wasm_header(wasm) && !has_contract_spec_section(wasm) {
            return Err(GaugeError::Spec(
                "no contractspecv0 section: is this a Soroban contract built with stellar contract build?"
                    .into(),
            ));
        }
        let entries = soroban_spec::read::from_wasm(wasm)
            .map_err(|e| GaugeError::Spec(format!("reading contract spec from wasm: {e}")))?;
        Ok(Self { entries })
    }

    fn function(&self, name: &str) -> Option<&ScSpecFunctionV0> {
        self.entries.iter().find_map(|e| match e {
            ScSpecEntry::FunctionV0(f) if f.name.to_utf8_string_lossy() == name => Some(f),
            _ => None,
        })
    }

    pub(crate) fn udt_struct(&self, name: &str) -> Option<&ScSpecUdtStructV0> {
        self.entries.iter().find_map(|e| match e {
            ScSpecEntry::UdtStructV0(s) if s.name.to_utf8_string_lossy() == name => Some(s),
            _ => None,
        })
    }

    pub(crate) fn udt_union(&self, name: &str) -> Option<&ScSpecUdtUnionV0> {
        self.entries.iter().find_map(|e| match e {
            ScSpecEntry::UdtUnionV0(s) if s.name.to_utf8_string_lossy() == name => Some(s),
            _ => None,
        })
    }

    pub(crate) fn udt_enum(&self, name: &str) -> Option<&ScSpecUdtEnumV0> {
        self.entries.iter().find_map(|e| match e {
            ScSpecEntry::UdtEnumV0(s) if s.name.to_utf8_string_lossy() == name => Some(s),
            _ => None,
        })
    }

    /// Every exported function a scenario can call, in spec order: the
    /// reserved `__`-prefixed ones (`__constructor`, `__check_auth`) are left
    /// out because the host calls them, not users.
    pub fn functions(&self) -> Vec<Function> {
        self.entries
            .iter()
            .filter_map(|e| match e {
                ScSpecEntry::FunctionV0(f) => Some(describe(f)),
                _ => None,
            })
            .filter(|f| !f.name.starts_with("__"))
            .collect()
    }

    /// The constructor's parameters, if the contract has one.
    pub fn constructor(&self) -> Option<Function> {
        self.function(CONSTRUCTOR).map(describe)
    }

    /// Converts `args` (a table keyed by parameter name, an array in
    /// parameter order, or nothing for a function without parameters) into
    /// the argument list for `function`.
    pub fn args(
        &self,
        function: &str,
        args: Option<&toml::Value>,
        resolver: &mut dyn AddressResolver,
    ) -> std::result::Result<Vec<ScVal>, String> {
        let f = self.function(function).ok_or_else(|| {
            let names: Vec<_> = self.functions().into_iter().map(|f| f.name).collect();
            format!(
                "contract has no function `{function}` (it has: {})",
                names.join(", ")
            )
        })?;
        convert::function_args(self, f, args, resolver)
    }
}

/// Name the SDK gives a contract constructor.
pub const CONSTRUCTOR: &str = "__constructor";

fn has_valid_wasm_header(wasm: &[u8]) -> bool {
    wasm.len() >= 8
        && wasm[..4] == [0x00, 0x61, 0x73, 0x6d]
        && wasm[4..8] == [0x01, 0x00, 0x00, 0x00]
}

fn read_u32_leb(bytes: &[u8], start: usize) -> Option<(u32, usize)> {
    let mut value = 0u32;
    for i in 0..5 {
        let pos = start + i;
        let b = *bytes.get(pos)?;
        value |= u32::from(b & 0x7f) << (i * 7);
        if b & 0x80 == 0 {
            return Some((value, pos + 1));
        }
    }
    None
}

fn has_contract_spec_section(wasm: &[u8]) -> bool {
    let mut pos = 8;
    while pos < wasm.len() {
        let section_id = wasm[pos];
        pos += 1;
        let (section_size, payload_start) = match read_u32_leb(wasm, pos) {
            Some(v) => v,
            None => return false,
        };
        pos = payload_start;
        let payload_end = match pos.checked_add(section_size as usize) {
            Some(end) if end <= wasm.len() => end,
            _ => return false,
        };
        if section_id == 0 {
            let payload = &wasm[pos..payload_end];
            let mut name_pos = 0;
            if let Some((name_len, after_len)) = read_u32_leb(payload, name_pos) {
                name_pos = after_len;
                if let Some(name_end) = name_pos.checked_add(name_len as usize) {
                    if name_end <= payload.len()
                        && &payload[name_pos..name_end] == b"contractspecv0"
                    {
                        return true;
                    }
                }
            }
        }
        pos = payload_end;
    }
    false
}

fn describe(f: &ScSpecFunctionV0) -> Function {
    Function {
        name: f.name.to_utf8_string_lossy(),
        params: f
            .inputs
            .iter()
            .map(|i| Param {
                name: i.name.to_utf8_string_lossy(),
                type_name: type_name(&i.type_),
            })
            .collect(),
        returns: f.outputs.first().map(type_name),
        doc: f.doc.to_utf8_string_lossy(),
    }
}

/// Rust-like spelling of a spec type, e.g. `Vec<Address>`.
pub fn type_name(t: &ScSpecTypeDef) -> String {
    use ScSpecTypeDef as T;
    match t {
        T::Val => "Val".into(),
        T::Bool => "bool".into(),
        T::Void => "()".into(),
        T::Error => "Error".into(),
        T::U32 => "u32".into(),
        T::I32 => "i32".into(),
        T::U64 => "u64".into(),
        T::I64 => "i64".into(),
        T::Timepoint => "Timepoint".into(),
        T::Duration => "Duration".into(),
        T::U128 => "u128".into(),
        T::I128 => "i128".into(),
        T::U256 => "U256".into(),
        T::I256 => "I256".into(),
        T::Bytes => "Bytes".into(),
        T::String => "String".into(),
        T::Symbol => "Symbol".into(),
        T::Address => "Address".into(),
        T::MuxedAddress => "MuxedAddress".into(),
        T::Option(o) => format!("Option<{}>", type_name(&o.value_type)),
        T::Result(r) => format!(
            "Result<{}, {}>",
            type_name(&r.ok_type),
            type_name(&r.error_type)
        ),
        T::Vec(v) => format!("Vec<{}>", type_name(&v.element_type)),
        T::Map(m) => format!(
            "Map<{}, {}>",
            type_name(&m.key_type),
            type_name(&m.value_type)
        ),
        T::Tuple(t) => format!(
            "({})",
            t.value_types
                .iter()
                .map(type_name)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        T::BytesN(b) => format!("BytesN<{}>", b.n),
        T::Udt(u) => u.name.to_utf8_string_lossy(),
    }
}

/// Re-exported so the runner can build addresses without its own
/// `stellar-xdr` dependency.
pub type Address = ScAddress;

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn counter() -> ContractSpec {
        let wasm = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/counter.wasm"
        ))
        .unwrap();
        ContractSpec::from_wasm(&wasm).unwrap()
    }

    #[test]
    fn lists_functions_without_constructor() {
        let names: Vec<_> = counter().functions().into_iter().map(|f| f.name).collect();
        assert!(names.contains(&"increment".to_string()), "{names:?}");
        assert!(names.contains(&"increment_many".to_string()));
        assert!(!names.contains(&CONSTRUCTOR.to_string()));
    }

    #[test]
    fn describes_params_and_return_type() {
        let f = counter()
            .functions()
            .into_iter()
            .find(|f| f.name == "increment")
            .unwrap();
        assert_eq!(
            f.params,
            vec![
                Param {
                    name: "user".into(),
                    type_name: "Address".into()
                },
                Param {
                    name: "by".into(),
                    type_name: "u32".into()
                },
            ]
        );
        assert_eq!(f.returns.as_deref(), Some("Result<u32, Error>"));
    }

    #[test]
    fn finds_constructor() {
        let c = counter().constructor().unwrap();
        assert_eq!(c.params[0].name, "admin");
    }

    /// A spec with an enum `Color { Red = 0, Blue = 2 }`, a function taking
    /// it, and `__check_auth`, built directly so no fixture is needed.
    pub(crate) fn synthetic() -> ContractSpec {
        use stellar_xdr::{
            ScSpecFunctionInputV0, ScSpecTypeUdt, ScSpecUdtEnumCaseV0, ScSpecUdtEnumV0,
        };
        let case = |name: &str, value| ScSpecUdtEnumCaseV0 {
            doc: Default::default(),
            name: name.try_into().unwrap(),
            value,
        };
        let func = |name: &str, inputs: Vec<ScSpecFunctionInputV0>| {
            ScSpecEntry::FunctionV0(ScSpecFunctionV0 {
                doc: Default::default(),
                name: name.try_into().unwrap(),
                inputs: inputs.try_into().unwrap(),
                outputs: Default::default(),
            })
        };
        ContractSpec {
            entries: vec![
                ScSpecEntry::UdtEnumV0(ScSpecUdtEnumV0 {
                    doc: Default::default(),
                    lib: Default::default(),
                    name: "Color".try_into().unwrap(),
                    cases: vec![case("Red", 0), case("Blue", 2)].try_into().unwrap(),
                }),
                func(
                    "paint",
                    vec![ScSpecFunctionInputV0 {
                        doc: Default::default(),
                        name: "color".try_into().unwrap(),
                        type_: ScSpecTypeDef::Udt(ScSpecTypeUdt {
                            name: "Color".try_into().unwrap(),
                        }),
                    }],
                ),
                func("__check_auth", vec![]),
            ],
        }
    }

    #[test]
    fn hides_reserved_functions() {
        let names: Vec<_> = synthetic()
            .functions()
            .into_iter()
            .map(|f| f.name)
            .collect();
        assert_eq!(names, vec!["paint".to_string()]);
    }

    #[test]
    fn rejects_non_wasm() {
        assert!(ContractSpec::from_wasm(b"not wasm").is_err());
    }

    #[test]
    fn reports_wasm_without_contract_spec_section() {
        let wasm = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        let err = ContractSpec::from_wasm(&wasm).unwrap_err();
        assert!(err
            .to_string()
            .contains("no contractspecv0 section: is this a Soroban contract built with stellar contract build?")
        );
    }
}
