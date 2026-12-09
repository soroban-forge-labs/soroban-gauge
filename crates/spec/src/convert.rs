//! `toml::Value` -> `ScVal`, guided by the spec type of each parameter.
//!
//! Supported today: every integer type up to 128 bits, bool, Symbol, String,
//! Bytes, BytesN, Address, Timepoint, Duration, Option, Vec, Map, tuples and
//! user-defined structs, unions and enums. Integers may be written as TOML
//! integers or as strings (needed above `i64::MAX`). The unsupported types
//! (U256, I256, MuxedAddress, Val, Error, Result) produce an error naming the
//! type.

use stellar_xdr::{
    Duration, Int128Parts, ScAddress, ScBytes, ScMap, ScMapEntry, ScSpecFunctionV0, ScSpecTypeDef,
    ScSpecUdtUnionCaseV0, ScString, ScSymbol, ScVal, ScVec, TimePoint, UInt128Parts,
};

use crate::{type_name, ContractSpec};

/// Turns a string from gauge.toml into an address. The runner implements
/// this: `@name` becomes a generated account, `@self` the contract under
/// test, and a `G...`/`C...` strkey is parsed as is.
pub trait AddressResolver {
    fn resolve(&mut self, literal: &str) -> Result<ScAddress, String>;
}

/// Resolver for checking arguments without running anything: accepts any
/// `@name` (including `@self`) and anything shaped like a `G...`/`C...`
/// strkey, and resolves them all to a placeholder address. Used by
/// `soroban-gauge check`.
#[derive(Debug, Default, Clone, Copy)]
pub struct AnyAddress;

impl AddressResolver for AnyAddress {
    fn resolve(&mut self, literal: &str) -> Result<ScAddress, String> {
        let ok = match literal.strip_prefix('@') {
            Some(name) => !name.is_empty(),
            None => {
                literal.len() == 56
                    && (literal.starts_with('G') || literal.starts_with('C'))
                    && literal
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b))
            }
        };
        if ok {
            Ok(ScAddress::Contract(stellar_xdr::ContractId(
                stellar_xdr::Hash([0; 32]),
            )))
        } else {
            Err(format!(
                "`{literal}` is not an address: use `@name`, `@self` or a G.../C... strkey"
            ))
        }
    }
}

/// Literal standing for `None` inside arrays, where a key cannot be left out.
const NONE: &str = "@none";

pub(crate) fn function_args(
    spec: &ContractSpec,
    f: &ScSpecFunctionV0,
    args: Option<&toml::Value>,
    resolver: &mut dyn AddressResolver,
) -> Result<Vec<ScVal>, String> {
    let fname = f.name.to_utf8_string_lossy();
    match args {
        None if f.inputs.is_empty() => Ok(vec![]),
        None => Err(format!(
            "`{fname}` takes {} argument(s) but none were given",
            f.inputs.len()
        )),
        Some(toml::Value::Table(t)) => {
            let known: Vec<String> = f
                .inputs
                .iter()
                .map(|i| i.name.to_utf8_string_lossy())
                .collect();
            if let Some(extra) = t.keys().find(|k| !known.contains(k)) {
                return Err(format!(
                    "`{fname}` has no parameter `{extra}` (parameters: {})",
                    known.join(", ")
                ));
            }
            f.inputs
                .iter()
                .map(|input| {
                    let name = input.name.to_utf8_string_lossy();
                    match (t.get(&name), &input.type_) {
                        (Some(v), ty) => value(spec, ty, v, resolver)
                            .map_err(|e| format!("argument `{name}`: {e}")),
                        (None, ScSpecTypeDef::Option(_)) => Ok(ScVal::Void),
                        (None, _) => Err(format!("missing argument `{name}`")),
                    }
                })
                .collect()
        }
        Some(toml::Value::Array(a)) => {
            if a.len() != f.inputs.len() {
                return Err(format!(
                    "`{fname}` takes {} argument(s), got {}",
                    f.inputs.len(),
                    a.len()
                ));
            }
            f.inputs
                .iter()
                .zip(a)
                .map(|(input, v)| {
                    value(spec, &input.type_, v, resolver).map_err(|e| {
                        format!("argument `{}`: {e}", input.name.to_utf8_string_lossy())
                    })
                })
                .collect()
        }
        Some(other) if f.inputs.len() == 1 => {
            value(spec, &f.inputs[0].type_, other, resolver).map_err(|e| {
                format!(
                    "argument `{}`: {e}",
                    f.inputs[0].name.to_utf8_string_lossy()
                )
            })
        }
        .map(|v| vec![v]),
        Some(_) => Err("args must be a table (by name) or an array (in order)".into()),
    }
}

fn int<T>(v: &toml::Value) -> Result<T, String>
where
    T: TryFrom<i64> + std::str::FromStr,
{
    match v {
        toml::Value::Integer(i) => T::try_from(*i).map_err(|_| format!("{i} is out of range")),
        toml::Value::String(s) => s
            .replace('_', "")
            .parse::<T>()
            .map_err(|_| format!("`{s}` is not a valid integer for this type")),
        other => Err(format!("expected an integer, got {}", other.type_str())),
    }
}

fn string(v: &toml::Value) -> Result<&str, String> {
    v.as_str()
        .ok_or_else(|| format!("expected a string, got {}", v.type_str()))
}

fn hex_bytes(v: &toml::Value) -> Result<Vec<u8>, String> {
    let s = string(v)?;
    hex::decode(s.strip_prefix("0x").unwrap_or(s)).map_err(|e| format!("bad hex `{s}`: {e}"))
}

fn sorted_map(mut entries: Vec<ScMapEntry>) -> Result<ScVal, String> {
    entries.sort_by(|a, b| a.key.cmp(&b.key));
    if entries.windows(2).any(|w| w[0].key == w[1].key) {
        return Err("duplicate map key".into());
    }
    Ok(ScVal::Map(Some(ScMap(
        entries.try_into().map_err(|_| "map too large")?,
    ))))
}

fn vec_val(items: Vec<ScVal>) -> Result<ScVal, String> {
    Ok(ScVal::Vec(Some(ScVec(
        items.try_into().map_err(|_| "vec too large")?,
    ))))
}

fn symbol(s: &str) -> Result<ScVal, String> {
    let char_count = s.chars().count();
    if char_count > 32 {
        return Err(format!(
            "`{s}` is not a valid Symbol: too long ({char_count} characters); at most 32 characters from `a-zA-Z0-9_`"
        ));
    }
    if let Some((position, ch)) = s
        .chars()
        .enumerate()
        .find(|(_, ch)| !ch.is_ascii_alphanumeric() && *ch != '_')
    {
        return Err(format!(
            "`{s}` is not a valid Symbol: character `{ch}` at position {} is not allowed; at most 32 characters from `a-zA-Z0-9_`",
            position + 1
        ));
    }
    Ok(ScVal::Symbol(ScSymbol(s.try_into().map_err(|_| {
        format!("`{s}` is not a valid Symbol: at most 32 characters from `a-zA-Z0-9_`")
    })?)))
}

/// Parses a map key written as a TOML table key (always a string).
fn key(
    spec: &ContractSpec,
    ty: &ScSpecTypeDef,
    k: &str,
    resolver: &mut dyn AddressResolver,
) -> Result<ScVal, String> {
    let as_value = match ty {
        ScSpecTypeDef::Bool => toml::Value::Boolean(k == "true"),
        _ => toml::Value::String(k.to_string()),
    };
    value(spec, ty, &as_value, resolver)
}

pub(crate) fn value(
    spec: &ContractSpec,
    ty: &ScSpecTypeDef,
    v: &toml::Value,
    resolver: &mut dyn AddressResolver,
) -> Result<ScVal, String> {
    use ScSpecTypeDef as T;
    Ok(match ty {
        T::Bool => ScVal::Bool(
            v.as_bool()
                .ok_or_else(|| format!("expected a bool, got {}", v.type_str()))?,
        ),
        T::Void => ScVal::Void,
        T::U32 => ScVal::U32(int(v)?),
        T::I32 => ScVal::I32(int(v)?),
        T::U64 => ScVal::U64(int(v)?),
        T::I64 => ScVal::I64(int(v)?),
        T::Timepoint => ScVal::Timepoint(TimePoint(int(v)?)),
        T::Duration => ScVal::Duration(Duration(int(v)?)),
        T::U128 => {
            let n: u128 = int(v)?;
            ScVal::U128(UInt128Parts {
                hi: (n >> 64) as u64,
                lo: n as u64,
            })
        }
        T::I128 => {
            let n: i128 = int(v)?;
            ScVal::I128(Int128Parts {
                hi: (n >> 64) as i64,
                lo: n as u64,
            })
        }
        T::Symbol => symbol(string(v)?)?,
        T::String => ScVal::String(ScString(
            string(v)?.try_into().map_err(|_| "string too long")?,
        )),
        T::Bytes => ScVal::Bytes(ScBytes(
            hex_bytes(v)?.try_into().map_err(|_| "bytes too long")?,
        )),
        T::BytesN(n) => {
            let b = hex_bytes(v)?;
            if b.len() != n.n as usize {
                return Err(format!("expected {} bytes, got {}", n.n, b.len()));
            }
            ScVal::Bytes(ScBytes(b.try_into().map_err(|_| "bytes too long")?))
        }
        T::Address => ScVal::Address(resolver.resolve(string(v)?)?),
        T::Option(o) => {
            if v.as_str() == Some(NONE) {
                ScVal::Void
            } else {
                value(spec, &o.value_type, v, resolver)?
            }
        }
        T::Vec(inner) => {
            let items = v
                .as_array()
                .ok_or_else(|| format!("expected an array, got {}", v.type_str()))?;
            vec_val(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        value(spec, &inner.element_type, item, resolver)
                            .map_err(|e| format!("[{i}]: {e}"))
                    })
                    .collect::<Result<_, _>>()?,
            )?
        }
        T::Tuple(t) => {
            let items = v
                .as_array()
                .ok_or_else(|| format!("expected an array, got {}", v.type_str()))?;
            if items.len() != t.value_types.len() {
                return Err(format!(
                    "expected a {}-tuple, got {} item(s)",
                    t.value_types.len(),
                    items.len()
                ));
            }
            vec_val(
                t.value_types
                    .iter()
                    .zip(items)
                    .map(|(ty, item)| value(spec, ty, item, resolver))
                    .collect::<Result<_, _>>()?,
            )?
        }
        T::Map(m) => {
            let table = v
                .as_table()
                .ok_or_else(|| format!("expected a table, got {}", v.type_str()))?;
            let entries = table
                .iter()
                .map(|(k, val)| {
                    Ok(ScMapEntry {
                        key: key(spec, &m.key_type, k, resolver)?,
                        val: value(spec, &m.value_type, val, resolver)
                            .map_err(|e| format!("[{k}]: {e}"))?,
                    })
                })
                .collect::<Result<_, String>>()?;
            sorted_map(entries)?
        }
        T::Udt(u) => udt(spec, &u.name.to_utf8_string_lossy(), v, resolver)?,
        T::U256 | T::I256 | T::MuxedAddress | T::Val | T::Error | T::Result(_) => {
            return Err(format!(
                "arguments of type {} are not supported yet",
                type_name(ty)
            ))
        }
    })
}

fn udt(
    spec: &ContractSpec,
    name: &str,
    v: &toml::Value,
    resolver: &mut dyn AddressResolver,
) -> Result<ScVal, String> {
    if let Some(s) = spec.udt_struct(name) {
        let is_tuple_struct = s
            .fields
            .first()
            .is_some_and(|f| f.name.to_utf8_string_lossy() == "0");
        if is_tuple_struct {
            let items = v
                .as_array()
                .ok_or_else(|| format!("{name} is a tuple struct: expected an array"))?;
            if items.len() != s.fields.len() {
                return Err(format!("{name} has {} field(s)", s.fields.len()));
            }
            return vec_val(
                s.fields
                    .iter()
                    .zip(items)
                    .map(|(f, item)| value(spec, &f.type_, item, resolver))
                    .collect::<Result<_, _>>()?,
            );
        }
        let table = v
            .as_table()
            .ok_or_else(|| format!("{name} is a struct: expected a table"))?;
        let entries = s
            .fields
            .iter()
            .map(|f| {
                let fname = f.name.to_utf8_string_lossy();
                let fv = table
                    .get(&fname)
                    .ok_or_else(|| format!("{name}: missing field `{fname}`"))?;
                Ok(ScMapEntry {
                    key: symbol(&fname)?,
                    val: value(spec, &f.type_, fv, resolver)
                        .map_err(|e| format!("{name}.{fname}: {e}"))?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        if let Some(extra) = table.keys().find(|k| {
            !s.fields
                .iter()
                .any(|f| &f.name.to_utf8_string_lossy() == *k)
        }) {
            return Err(format!("{name} has no field `{extra}`"));
        }
        return sorted_map(entries);
    }

    if let Some(e) = spec.udt_enum(name) {
        return match v {
            toml::Value::String(case) => e
                .cases
                .iter()
                .find(|c| c.name.to_utf8_string_lossy() == *case)
                .map(|c| ScVal::U32(c.value))
                .ok_or_else(|| format!("{name} has no case `{case}`")),
            other => {
                let n: u32 = int(other)?;
                if e.cases.iter().any(|c| c.value == n) {
                    Ok(ScVal::U32(n))
                } else {
                    let cases: Vec<String> = e
                        .cases
                        .iter()
                        .map(|c| format!("{} = {}", c.name.to_utf8_string_lossy(), c.value))
                        .collect();
                    Err(format!(
                        "{n} is not a case of {name} (cases: {})",
                        cases.join(", ")
                    ))
                }
            }
        };
    }

    if let Some(u) = spec.udt_union(name) {
        // "Case" for a unit case; ["Case", values...] for a tuple case.
        let (case, rest): (&str, &[toml::Value]) = match v {
            toml::Value::String(s) => (s.as_str(), &[]),
            toml::Value::Array(a) if !a.is_empty() => (string(&a[0])?, &a[1..]),
            _ => {
                return Err(format!(
                    "{name} is a union: expected \"Case\" or [\"Case\", ...]"
                ))
            }
        };
        for c in u.cases.iter() {
            match c {
                ScSpecUdtUnionCaseV0::VoidV0(c) if c.name.to_utf8_string_lossy() == case => {
                    if !rest.is_empty() {
                        return Err(format!("{name}::{case} takes no values"));
                    }
                    return vec_val(vec![symbol(case)?]);
                }
                ScSpecUdtUnionCaseV0::TupleV0(c) if c.name.to_utf8_string_lossy() == case => {
                    if rest.len() != c.type_.len() {
                        return Err(format!("{name}::{case} takes {} value(s)", c.type_.len()));
                    }
                    let mut items = vec![symbol(case)?];
                    for (ty, item) in c.type_.iter().zip(rest) {
                        items.push(value(spec, ty, item, resolver)?);
                    }
                    return vec_val(items);
                }
                _ => {}
            }
        }
        return Err(format!("{name} has no case `{case}`"));
    }

    Err(format!("type `{name}` is not defined in the contract spec"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellar_xdr::{ContractId, Hash};

    #[test]
    fn any_address_accepts_aliases_and_strkeys_only() {
        let mut r = AnyAddress;
        assert!(r.resolve("@alice").is_ok());
        assert!(r.resolve("@self").is_ok());
        assert!(r
            .resolve("GAAZI4TCR3TY5OJHCTJC2A4QSY6CJWJH5IAJTGKIN2ER7LBNVKOCCWN7")
            .is_ok());
        assert!(r.resolve("@").is_err());
        assert!(r.resolve("alice").is_err());
        assert!(r.resolve("G123").is_err());
    }

    /// Gives every distinct name its own contract address, deterministically.
    struct Fake(Vec<String>);
    impl AddressResolver for Fake {
        fn resolve(&mut self, s: &str) -> Result<ScAddress, String> {
            if !s.starts_with('@') {
                return Err(format!("not an alias: {s}"));
            }
            let i = match self.0.iter().position(|n| n == s) {
                Some(i) => i,
                None => {
                    self.0.push(s.into());
                    self.0.len() - 1
                }
            };
            Ok(ScAddress::Contract(ContractId(Hash([i as u8; 32]))))
        }
    }

    fn spec() -> ContractSpec {
        crate::tests::counter()
    }

    fn parse(s: &str) -> toml::Value {
        toml::from_str::<toml::Table>(&format!("v = {s}")).unwrap()["v"].clone()
    }

    #[test]
    fn named_args_follow_parameter_order() {
        let args = spec()
            .args(
                "increment",
                Some(&parse("{ by = 3, user = \"@alice\" }")),
                &mut Fake(vec![]),
            )
            .unwrap();
        assert!(matches!(args[0], ScVal::Address(_)));
        assert_eq!(args[1], ScVal::U32(3));
    }

    #[test]
    fn positional_args_work() {
        let args = spec()
            .args(
                "increment",
                Some(&parse("[\"@alice\", 1]")),
                &mut Fake(vec![]),
            )
            .unwrap();
        assert_eq!(args.len(), 2);
    }

    #[test]
    fn same_alias_same_address() {
        let mut r = Fake(vec![]);
        let args = spec()
            .args(
                "increment_many",
                Some(&parse("[[\"@a\", \"@b\", \"@a\"]]")),
                &mut r,
            )
            .unwrap();
        let ScVal::Vec(Some(v)) = &args[0] else {
            panic!()
        };
        assert_eq!(v[0], v[2]);
        assert_ne!(v[0], v[1]);
    }

    #[test]
    fn reports_unknown_parameter_and_function() {
        let e = spec()
            .args(
                "increment",
                Some(&parse("{ user = \"@a\", by = 1, extra = 2 }")),
                &mut Fake(vec![]),
            )
            .unwrap_err();
        assert!(e.contains("no parameter `extra`"), "{e}");
        let e = spec().args("nope", None, &mut Fake(vec![])).unwrap_err();
        assert!(e.contains("no function `nope`"), "{e}");
    }

    fn map_type(key: ScSpecTypeDef) -> ScSpecTypeDef {
        use stellar_xdr::ScSpecTypeMap;
        ScSpecTypeDef::Map(Box::new(ScSpecTypeMap {
            key_type: Box::new(key),
            value_type: Box::new(ScSpecTypeDef::I128),
        }))
    }

    #[test]
    fn map_u32_keys_convert_from_table_keys() {
        let result = value(
            &spec(),
            &map_type(ScSpecTypeDef::U32),
            &parse("{ 7 = \"100\" }"),
            &mut Fake(vec![]),
        )
        .unwrap();
        assert!(matches!(result, ScVal::Map(Some(_))));
    }

    #[test]
    fn map_address_keys_accept_aliases() {
        let mut resolver = Fake(vec![]);
        let result = value(
            &spec(),
            &map_type(ScSpecTypeDef::Address),
            &parse("{ \"@alice\" = \"100\" }"),
            &mut resolver,
        )
        .unwrap();
        assert!(matches!(result, ScVal::Map(Some(_))));
    }

    #[test]
    fn map_symbol_keys_convert_from_table_keys() {
        let result = value(
            &spec(),
            &map_type(ScSpecTypeDef::Symbol),
            &parse("{ tokens = \"100\" }"),
            &mut Fake(vec![]),
        )
        .unwrap();
        assert!(matches!(result, ScVal::Map(Some(_))));
    }

    #[test]
    fn reports_missing_and_out_of_range() {
        let e = spec()
            .args(
                "increment",
                Some(&parse("{ user = \"@a\" }")),
                &mut Fake(vec![]),
            )
            .unwrap_err();
        assert!(e.contains("missing argument `by`"), "{e}");
        let e = spec()
            .args(
                "increment",
                Some(&parse("{ user = \"@a\", by = -1 }")),
                &mut Fake(vec![]),
            )
            .unwrap_err();
        assert!(e.contains("out of range"), "{e}");
    }

    #[test]
    fn symbol_errors_explain_the_rule_and_offending_character() {
        let too_long = "a".repeat(33);
        let err = symbol(&too_long).unwrap_err();
        assert!(err.contains("too long"), "{err}");
        assert!(err.contains("32 characters"), "{err}");

        let err = symbol("my-sym").unwrap_err();
        assert!(err.contains("character `-`"), "{err}");
        assert!(err.contains("position 3"), "{err}");
        assert!(err.contains("a-zA-Z0-9_"), "{err}");
    }

    #[test]
    fn big_integers_as_strings() {
        let s = spec();
        let v = value(
            &s,
            &ScSpecTypeDef::I128,
            &parse("\"-170141183460469231731687303715884105728\""),
            &mut Fake(vec![]),
        )
        .unwrap();
        assert_eq!(
            v,
            ScVal::I128(Int128Parts {
                hi: i64::MIN,
                lo: 0
            })
        );
        let v = value(
            &s,
            &ScSpecTypeDef::U128,
            &parse("\"1_000_000_000_000_000_000_000\""),
            &mut Fake(vec![]),
        )
        .unwrap();
        let ScVal::U128(p) = v else { panic!() };
        assert_eq!(
            ((p.hi as u128) << 64) | p.lo as u128,
            1_000_000_000_000_000_000_000
        );
    }

    #[test]
    fn bytes_n_checks_length() {
        let s = spec();
        let ty = ScSpecTypeDef::BytesN(stellar_xdr::ScSpecTypeBytesN { n: 2 });
        assert!(value(&s, &ty, &parse("\"0xabcd\""), &mut Fake(vec![])).is_ok());
        assert!(value(&s, &ty, &parse("\"abcdef\""), &mut Fake(vec![])).is_err());
    }

    #[test]
    fn enum_integers_must_be_cases() {
        let s = crate::tests::synthetic();
        let ok = s
            .args("paint", Some(&parse("{ color = 2 }")), &mut Fake(vec![]))
            .unwrap();
        assert_eq!(ok, vec![ScVal::U32(2)]);
        let by_name = s
            .args(
                "paint",
                Some(&parse("{ color = \"Blue\" }")),
                &mut Fake(vec![]),
            )
            .unwrap();
        assert_eq!(by_name, vec![ScVal::U32(2)]);
        let e = s
            .args("paint", Some(&parse("{ color = 1 }")), &mut Fake(vec![]))
            .unwrap_err();
        assert!(
            e.contains("1 is not a case of Color (cases: Red = 0, Blue = 2)"),
            "{e}"
        );
    }

    #[test]
    fn unsupported_types_say_so() {
        let e = value(
            &spec(),
            &ScSpecTypeDef::U256,
            &parse("1"),
            &mut Fake(vec![]),
        )
        .unwrap_err();
        assert!(e.contains("U256"), "{e}");
    }
}
