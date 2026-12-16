//! Podepisování aktualizací (Ed25519).
//!
//!   ts-sign keygen <soubor_soukromeho_klice>   – vytvoří nový pár klíčů
//!   ts-sign sign <soubor> [--key <soubor_klice>] – vytvoří <soubor>.sig
//!   ts-sign verify <soubor> <verejny_klic_hex>
//!
//! Soukromý klíč lze předat i proměnnou prostředí TS_SIGNING_KEY (hex), např. v GitHub Actions.

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use std::process::exit;

fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn hex_decode(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("neplatný hex"))
        .collect()
}

fn die(m: &str) -> ! {
    eprintln!("{m}");
    exit(1)
}

fn load_key(args: &[String]) -> SigningKey {
    let hex = match args.iter().position(|a| a == "--key") {
        Some(i) => std::fs::read_to_string(args.get(i + 1).unwrap_or_else(|| die("chybí cesta za --key")))
            .unwrap_or_else(|e| die(&format!("nelze číst klíč: {e}"))),
        None => std::env::var("TS_SIGNING_KEY").unwrap_or_else(|_| die("zadejte --key <soubor> nebo TS_SIGNING_KEY")),
    };
    let seed: [u8; 32] = hex_decode(&hex).try_into().unwrap_or_else(|_| die("soukromý klíč musí mít 32 bajtů (64 hex znaků)"));
    SigningKey::from_bytes(&seed)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("keygen") => {
            let out = args.get(1).unwrap_or_else(|| die("použití: ts-sign keygen <soubor>"));
            if std::path::Path::new(out).exists() {
                die("soubor už existuje – nepřepisuji existující klíč");
            }
            let mut seed = [0u8; 32];
            getrandom::getrandom(&mut seed).unwrap_or_else(|e| die(&e.to_string()));
            let sk = SigningKey::from_bytes(&seed);
            std::fs::write(out, hex_encode(&seed)).unwrap_or_else(|e| die(&e.to_string()));
            println!("{}", hex_encode(&sk.verifying_key().to_bytes()));
        }
        Some("sign") => {
            let file = args.get(1).unwrap_or_else(|| die("použití: ts-sign sign <soubor> [--key <soubor>]"));
            let sk = load_key(&args);
            let data = std::fs::read(file).unwrap_or_else(|e| die(&e.to_string()));
            let sig = sk.sign(&data);
            let out = format!("{file}.sig");
            std::fs::write(&out, hex_encode(&sig.to_bytes())).unwrap_or_else(|e| die(&e.to_string()));
            println!("podepsáno: {out} (veřejný klíč {})", hex_encode(&sk.verifying_key().to_bytes()));
        }
        Some("verify") => {
            let (Some(file), Some(pk)) = (args.get(1), args.get(2)) else {
                die("použití: ts-sign verify <soubor> <verejny_klic_hex>")
            };
            let data = std::fs::read(file).unwrap_or_else(|e| die(&e.to_string()));
            let sig_hex = std::fs::read_to_string(format!("{file}.sig")).unwrap_or_else(|e| die(&e.to_string()));
            let pk: [u8; 32] = hex_decode(pk).try_into().unwrap_or_else(|_| die("špatný veřejný klíč"));
            let sig: [u8; 64] = hex_decode(&sig_hex).try_into().unwrap_or_else(|_| die("špatný podpis"));
            let vk = VerifyingKey::from_bytes(&pk).unwrap_or_else(|e| die(&e.to_string()));
            match vk.verify(&data, &Signature::from_bytes(&sig)) {
                Ok(()) => println!("podpis OK"),
                Err(_) => die("PODPIS NESOUHLASÍ"),
            }
        }
        _ => die("použití: ts-sign keygen|sign|verify …"),
    }
}
