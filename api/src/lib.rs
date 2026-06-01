#![warn(rustdoc::missing_crate_level_docs)]
#![warn(missing_docs)]
//! Api contains the versions of the Clair CRDs.

use k8s_openapi::api::core::v1::{ConfigMapKeySelector, SecretKeySelector};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use validator::Validate;

pub mod v1alpha1;

/// GROUP is the kubernetes API group.
pub static GROUP: &str = "clairproject.org";

/// RefConfigOrSecret references either a ConfigMap key or a Secret key.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, Validate, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RefConfigOrSecret {
    /// Secret indicates the Secret and key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<SecretKeySelector>,
    /// Config_map indicates the ConfigMap and key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_map: Option<ConfigMapKeySelector>,
}

#[cfg(test)]
mod tests {
    use kube::core::{CustomResourceExt, Resource};

    #[cfg(test)]
    mod clair {
        use super::*;
        use crate::v1alpha1::Clair;

        #[test]
        fn crd_name() {
            assert_eq!(Clair::crd_name(), "clairs.clairproject.org");
        }

        #[test]
        fn kind() {
            assert_eq!(Clair::kind(&()), "Clair");
        }

        #[test]
        fn api_version() {
            assert_eq!(Clair::api_version(&()), "clairproject.org/v1alpha1");
        }
    }

    #[cfg(test)]
    mod indexer {
        use super::*;
        use crate::v1alpha1::Indexer;

        #[test]
        fn crd_name() {
            assert_eq!(Indexer::crd_name(), "indexers.clairproject.org");
        }

        #[test]
        fn kind() {
            assert_eq!(Indexer::kind(&()), "Indexer");
        }

        #[test]
        fn api_version() {
            assert_eq!(Indexer::api_version(&()), "clairproject.org/v1alpha1");
        }
    }

    #[cfg(test)]
    mod matcher {
        use super::*;
        use crate::v1alpha1::Matcher;

        #[test]
        fn crd_name() {
            assert_eq!(Matcher::crd_name(), "matchers.clairproject.org");
        }

        #[test]
        fn kind() {
            assert_eq!(Matcher::kind(&()), "Matcher");
        }

        #[test]
        fn api_version() {
            assert_eq!(Matcher::api_version(&()), "clairproject.org/v1alpha1");
        }
    }
}
