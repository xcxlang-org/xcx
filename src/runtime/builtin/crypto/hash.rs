use std::sync::Arc;
use crate::vm::value::Value;

pub fn hash_impl(data: Vec<u8>, algo: String) -> Result<Value, String> {
    let bytes = &data;

    match algo.as_str() {
        "bcrypt" => {
            let s = String::from_utf8_lossy(bytes).into_owned();
            bcrypt::hash(&*s, bcrypt::DEFAULT_COST)
                .map(|h| Value::from_string(Arc::new(crate::vm::object::StringObj::new(h.into_bytes()))))
                .map_err(|e| format!("bcrypt: {}", e))
        }
        "argon2" => {
            use argon2::PasswordHasher;
            let mut salt_bytes = [0u8; 16];
            rand::fill(&mut salt_bytes);
            let salt = argon2::password_hash::SaltString::encode_b64(&salt_bytes).unwrap();
            let argon2_inst = argon2::Argon2::default();
            argon2_inst.hash_password(bytes, &salt)
                .map(|h| Value::from_string(Arc::new(crate::vm::object::StringObj::new(h.to_string().into_bytes()))))
                .map_err(|e| format!("argon2: {}", e))
        }
        "base64_encode" => {
            use base64::Engine;
            let encoded = base64::engine::general_purpose::STANDARD.encode(&*bytes);
            Ok(Value::from_string(Arc::new(crate::vm::object::StringObj::new(encoded.into_bytes()))))
        }
        "base64_decode" => {
            use base64::Engine;
            let s = String::from_utf8_lossy(&bytes);
            match base64::engine::general_purpose::STANDARD.decode(s.as_ref()) {
                Ok(decoded) => Ok(Value::from_string(Arc::new(crate::vm::object::StringObj::new(decoded)))),
                Err(_) => Err("invalid base64 input".to_string()),
            }
        }
        "sha256" => {
            use sha2::Digest;
            let mut hasher = sha2::Sha256::new();
            hasher.update(&*bytes);
            let digest = hasher.finalize();
            let hex: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
            Ok(Value::from_string(Arc::new(crate::vm::object::StringObj::new(hex.into_bytes()))))
        }
        _ => Err(format!("unknown algorithm '{}'", algo)),
    }
}


pub fn verify_impl(password: String, hashed: String, algo: String) -> bool {
    match algo.as_str() {
        "bcrypt" => bcrypt::verify(&*password, &*hashed).unwrap_or(false),
        "argon2" => {
            use argon2::PasswordVerifier;
            if let Ok(parsed_hash) = argon2::PasswordHash::new(&hashed) {
                let verify_res = argon2::Argon2::default().verify_password(password.as_bytes(), &parsed_hash);
                verify_res.is_ok()
            } else { 
                false 
            }
        }
        _ => false,
    }
}
