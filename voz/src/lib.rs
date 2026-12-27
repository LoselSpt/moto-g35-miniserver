//! Motor da assistente de voz: aprende uma palavra e comandos com a voz de quem usa.

#[cfg(test)]
mod apoio;
pub mod atributos;
pub mod base;
pub mod detector;
pub mod paralelo;
pub mod rede;
pub mod som;
pub mod treino;
