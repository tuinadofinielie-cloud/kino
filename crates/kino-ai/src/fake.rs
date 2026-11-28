//! Faux fournisseurs pour les tests : aucune machine, aucun modèle, aucun réseau. Les réponses des fonctions
//! (transcription, masques, fichiers générés) s'y ajoutent avec chaque étape du jalon 7.

use crate::providers::{Availability, Provider, ProviderKind};
use crate::Capability;

pub struct Fake {
    name: String,
    capabilities: Vec<Capability>,
    availability: Availability,
}

impl Fake {
    /// Un faux prêt pour ces fonctions.
    pub fn ready(name: &str, capabilities: &[Capability]) -> Fake {
        Fake { name: name.into(), capabilities: capabilities.to_vec(), availability: Availability::Ready }
    }

    /// Un faux qui n'est pas prêt, avec l'explication donnée.
    pub fn missing(name: &str, capabilities: &[Capability], why: &str) -> Fake {
        Fake { name: name.into(), capabilities: capabilities.to_vec(), availability: Availability::Missing(why.into()) }
    }
}

impl Provider for Fake {
    fn name(&self) -> &str {
        &self.name
    }

    fn label(&self) -> &str {
        &self.name
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::Fake
    }

    fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    fn availability(&self) -> Availability {
        self.availability.clone()
    }
}
