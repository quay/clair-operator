//! Schema holds JSON Schema validation and linting code.
use std::{
    collections::HashMap,
    fmt::{Display, Formatter},
    hash::{BuildHasher, RandomState},
    sync::{Arc, LazyLock, RwLock},
};

use cel::{Context, Program, SerializationError, Value as CelValue, objects::ValueType};
use jsonschema::{
    Keyword, ValidationError, ValidationOptions, Validator, paths::Location, validator_for,
};
use serde_json::{Map, Value, from_str};

const CEL_LINT: &str = "celLint";
const CEL_VALIDATE: &str = "celValidate";

/// A [`CelKeywordFactory`] for this process.
static FACTORY: LazyLock<CelFactory> = LazyLock::new(CelFactory::default);

/// Options returns a default [`ValidationOptions`].
//
// NOTE(hank): I'm pretty sure the `'static` lifetime is correct, but also not sure what motivated
// the addition of the lifetime to the `jsonschema` package.
#[inline]
fn options() -> ValidationOptions<'static> {
    jsonschema::options().with_keyword(CEL_VALIDATE, |parent, value, path| {
        let v = FACTORY.create(Which::Validate, parent, value, path)?;
        Ok(Box::new(v))
    })
}

/// The JSON Schema for a Clair configuration.
static CONFIG_SCHEMA: LazyLock<Value> = LazyLock::new(|| {
    // Lots of macros because this is constructed in `build.rs`.
    static SCHEMA: &str = include_str!(concat!(env!("OUT_DIR"), "/schema.json"));
    from_str(SCHEMA).expect("static JSON")
});

/// The JSON Schema for JSON Patches.
static PATCH_SCHEMA: LazyLock<Value> = LazyLock::new(|| {
    static SCHEMA: &str = include_str!("json-patch.schema.json");
    from_str(SCHEMA).expect("static JSON")
});

/// JSON Schema validator for a Clair configuration.
pub static CONFIG: LazyLock<Validator> =
    LazyLock::new(|| options().build(&CONFIG_SCHEMA).expect("schema is valid"));

/// JSON Schema validator for a JSON Patch.
pub static PATCH: LazyLock<Validator> =
    LazyLock::new(|| validator_for(&PATCH_SCHEMA).expect("schema is valid"));

/// JSON Schema validator for a Clair configuration with lints enabled.
static LINTS: LazyLock<Validator> = LazyLock::new(|| {
    options()
        .with_keyword(CEL_LINT, |parent, value, path| {
            let l = FACTORY.create(Which::Lint, parent, value, path)?;
            Ok(Box::new(l))
        })
        .build(&CONFIG_SCHEMA)
        .expect("schema is valid")
});

/// Lint runs validation and additional lints for a Clair configuration on the provided
/// document.
pub fn lint(doc: &Value) -> impl Iterator<Item = String> {
    LINTS.iter_errors(doc).map(|err| err.to_string())
}

/// Factory for [`ValidationOptions::with_keyword`].
///
/// The `create` method caches CEL compilations.
#[derive(Default)]
struct CelFactory {
    prog: RwLock<HashMap<u64, Arc<Program>>>,
    state: RandomState,
}

impl CelFactory {
    /// Created returns a [`Cel`] value that implements [`Keyword`].
    ///
    /// The `which` parameter is only used for constructing the error results.
    fn create<'v>(
        &self,
        which: Which,
        _parent: &'v Map<String, Value>,
        value: &'v Value,
        path: Location,
    ) -> Result<Cel, ValidationError<'v>> {
        let mut prog = Vec::new();
        let array = value
            .as_array()
            .map(|vs| vs.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>());
        let strval = value.as_str().map(|s| vec![s]);
        let exprs = strval.into_iter().chain(array).flatten();
        for expr in exprs {
            let id = self.state.hash_one(expr);
            {
                let map = self.prog.read().expect("mutex is not poisoned");
                if let Some(p) = map.get(&id).cloned() {
                    prog.push(p);
                    continue;
                }
            }
            let p = {
                let prog = Program::compile(expr)
                    .map_err(|err| ValidationError::custom(err.to_string()))
                    .map(Arc::new)?;
                let mut map = self.prog.write().expect("mutex is not poisoned");
                map.entry(id).or_insert(prog).clone()
            };
            prog.push(p);
        }
        Ok(Cel { which, prog, path })
    }
}

/// Which is which flavor of CEL lints are occurring.
enum Which {
    Lint,
    Validate,
}

impl Display for Which {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lint => f.write_str(CEL_LINT),
            Self::Validate => f.write_str(CEL_VALIDATE),
        }
    }
}

/// Cel executes a CEL program against an instance.
///
/// The JSON Value being evaluated is bound to `self` in the CEL environment.
///
/// Returning `null` or `true` from the CEL expression is a valid result.
/// Anything else will cause a validation error.
struct Cel {
    which: Which,
    prog: Vec<Arc<Program>>,
    path: Location,
}

impl Cel {
    fn exec<'i>(
        &self,
        instance: &'i Value,
    ) -> Result<Vec<Result<CelValue, ValidationError<'i>>>, SerializationError> {
        let mut context = Context::default();
        context.add_variable("self", instance)?;
        let v = self
            .prog
            .iter()
            .map(|p| {
                p.execute(&context)
                    .map_err(|err| ValidationError::custom(err.to_string()))
            })
            .collect();
        Ok(v)
    }
}

impl Keyword<'_> for Cel {
    fn validate<'i>(&self, instance: &'i Value) -> Result<(), ValidationError<'i>> {
        let out = self
            .exec(instance)
            .map_err(|err| ValidationError::custom(err.to_string()))?;
        for res in out {
            let val = res?;
            let err = match val {
                CelValue::Null | CelValue::Bool(true) => continue,
                CelValue::Bool(false) => {
                    return Err(ValidationError::custom(format!(
                        "{} {}: reported false",
                        self.which, self.path
                    )));
                }

                CelValue::List(vs) => match vs.first() {
                    None => continue,
                    Some(v) => match v {
                        CelValue::String(s) => s.clone(),
                        _ => {
                            return Err(ValidationError::custom(
                                v.error_expected_type(ValueType::String).to_string(),
                            ));
                        }
                    },
                },

                CelValue::String(s) => s,
                _ => {
                    return Err(ValidationError::custom(format!(
                        "unexpected return from CEL expression: {:?}",
                        val.type_of()
                    )));
                }
            };
            return Err(ValidationError::custom(format!(
                "{} {}: {err:?}",
                self.which, self.path
            )));
        }
        Ok(())
    }

    fn is_valid(&self, instance: &Value) -> bool {
        self.exec(instance).is_ok_and(|vs| {
            vs.into_iter().all(|v| {
                v.is_ok_and(|v| match v {
                    CelValue::Null => true,
                    CelValue::Bool(b) => b,
                    _ => false,
                })
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn simple() {
        let schema = json!({
            "type": "object",
            "celValidate": "self.a == \"a\"",
            "properties": {
                "a":{
                    "type": "string",
                },
            },
        });

        let validator = jsonschema::options()
            .with_keyword(CEL_VALIDATE, |parent, value, path| {
                let v = FACTORY.create(Which::Validate, parent, value, path)?;
                Ok(Box::new(v))
            })
            .build(&schema)
            .expect("static schema builds");

        assert!(
            validator.validate(&json!({"a": "a"})).is_ok(),
            "cel expression should be true"
        );
        assert!(
            validator.validate(&json!({"a": "b"})).is_err(),
            "cel expression should be false"
        );
    }
}
