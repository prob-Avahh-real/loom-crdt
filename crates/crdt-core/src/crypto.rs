use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::RngCore;

use crate::error::CrdtError;
use crate::id::PeerId;

/// Local Ed25519 identity. The secret never leaves the peer that created it.
#[derive(Clone)]
pub struct Identity {
    signing: SigningKey,
}

impl Identity {
    pub fn generate() -> Self {
        let mut secret = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut secret);
        Self::from_secret(secret)
    }

    pub fn from_secret(secret: [u8; 32]) -> Self {
        Self {
            signing: SigningKey::from_bytes(&secret),
        }
    }

    pub fn secret_bytes(&self) -> [u8; 32] {
        self.signing.to_bytes()
    }

    pub fn public_bytes(&self) -> [u8; 32] {
        self.signing.verifying_key().to_bytes()
    }

    pub fn peer_id(&self) -> PeerId {
        PeerId::from_bytes(self.public_bytes())
    }

    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.signing.sign(message).to_bytes()
    }
}

pub fn verify(
    public_key: &[u8; 32],
    message: &[u8],
    signature: &[u8; 64],
) -> Result<(), CrdtError> {
    let verifying =
        VerifyingKey::from_bytes(public_key).map_err(|_| CrdtError::InvalidPublicKey)?;
    let signature = Signature::from_bytes(signature);
    verifying
        .verify(message, &signature)
        .map_err(|_| CrdtError::BadSignature {
            peer: PeerId::from_bytes(*public_key).short(),
            seq: 0,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_round_trip_and_reject_tampering() {
        let id = Identity::from_secret([7u8; 32]);
        let msg = b"loom-crdt";
        let sig = id.sign(msg);
        verify(&id.public_bytes(), msg, &sig).unwrap();

        let mut bad = sig;
        bad[0] ^= 0xff;
        assert!(verify(&id.public_bytes(), msg, &bad).is_err());
        assert!(verify(&id.public_bytes(), b"other", &sig).is_err());
    }
}
