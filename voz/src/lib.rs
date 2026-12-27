//! Assistente de voz do mini server: acorda com uma palavra, aprende com a voz de quem usa e comanda uma TV Roku.

#[cfg(test)]
mod apoio;
pub mod atributos;
pub mod base;
pub mod dados;
pub mod detector;
pub mod escriba;
pub mod escuta;
pub mod fala;
pub mod intencao;
pub mod paralelo;
pub mod rede;
pub mod servidor;
pub mod som;
pub mod transcricao;
pub mod treino;
pub mod tv;
