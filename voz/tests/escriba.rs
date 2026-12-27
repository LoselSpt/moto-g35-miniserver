//! Usa o programa de verdade como processo à parte, do jeito que a assistente faz.

use std::path::Path;

use miniserver_voz::escriba::Escriba;

const PROGRAMA: &str = env!("CARGO_BIN_EXE_miniserver-voz");

#[tokio::test]
async fn escreve_e_termina() {
    let modelo = Path::new(env!("CARGO_MANIFEST_DIR")).join("modelos/fala");
    if !modelo.exists() {
        eprintln!("teste pulado: falta o modelo em {}", modelo.display());
        return;
    }
    let escriba = Escriba::chamar(Path::new(PROGRAMA), &modelo).unwrap();
    // Um segundo de silêncio. O texto depende do processador: sem as instruções certas, o motor perde precisão.
    assert!(escriba.escrever(&[0; 32_000]).await.is_ok());
}

#[tokio::test]
async fn conta_quando_algo_da_errado() {
    let escriba = Escriba::chamar(Path::new(PROGRAMA), Path::new("pasta-que-nao-existe")).unwrap();
    assert!(escriba.escrever(&[0; 32_000]).await.is_err());
    assert!(Escriba::chamar(Path::new("programa-que-nao-existe"), Path::new("")).is_err());
}
