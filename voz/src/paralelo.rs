//! Divide contas pesadas entre os núcleos.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// Metade dos núcleos: o resto do servidor continua respondendo durante o treino.
fn trabalhadores() -> usize {
    thread::available_parallelism().map_or(1, |nucleos| nucleos.get().div_ceil(2))
}

/// Aplica `conta` a cada item e devolve os resultados na mesma ordem.
pub fn mapear<T: Sync, R: Send>(itens: &[T], conta: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let proximo = AtomicUsize::new(0);
    // Cada um pega o próximo item livre, porque os núcleos do celular têm velocidades diferentes.
    let trabalhar = || {
        std::iter::from_fn(|| {
            let lugar = proximo.fetch_add(1, Ordering::Relaxed);
            itens.get(lugar).map(|item| (lugar, conta(item)))
        })
        .collect::<Vec<_>>()
    };
    let mut prontos: Vec<(usize, R)> = thread::scope(|escopo| {
        let tarefas: Vec<_> = (0..trabalhadores().min(itens.len()))
            .map(|_| escopo.spawn(trabalhar))
            .collect();
        tarefas
            .into_iter()
            .flat_map(|tarefa| tarefa.join().expect("uma das contas falhou"))
            .collect()
    });
    prontos.sort_unstable_by_key(|(lugar, _)| *lugar);
    prontos
        .into_iter()
        .map(|(_, resultado)| resultado)
        .collect()
}

#[cfg(test)]
mod testes {
    #[test]
    fn devolve_na_ordem() {
        let itens: Vec<u32> = (0..1000).collect();
        let dobro: Vec<u32> = itens.iter().map(|item| item * 2).collect();
        assert_eq!(super::mapear(&itens, |item| item * 2), dobro);
        assert!(super::mapear(&[0u32; 0], |item| *item).is_empty());
    }
}
