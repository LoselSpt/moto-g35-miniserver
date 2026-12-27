# Assistente de voz

Uma assistente que acorda com a palavra que você escolher, aprende com a sua voz e controla uma TV Roku. Tudo é ouvido e entendido dentro do celular: o som não sai dele, e não há conta nem serviço na nuvem.

Ela não entende conversa livre. Reconhece os comandos que você gravou, como "abre a Netflix" ou "abaixa o volume".

## Ensinar

Abra `http://IP_DO_CELULAR:8081` no navegador. A página segue esta ordem:

| Passo | O que fazer | Para quê |
| :--- | :--- | :--- |
| 1. Palavra | 12 gravações de 3 s, cada uma de um jeito | Aprender como você a diz |
| 2. Palavras parecidas | 8 palavras, que a página sugere | Não acordar com elas |
| 3. Som da sala | De 10 min a 1 h com a TV ligada | Ignorar o barulho da casa |
| 4. Treinar a palavra | Esperar cerca de meio minuto | Ver quantas falas ela reconhece |
| 5. Comandos | Gravar cada frase 4 vezes e treinar | Saber o que pedir à TV |
| 6. TV | Procurar na rede | Saber para onde mandar os comandos |

Depois, ligue a escuta no topo da página. Diga a palavra e, em até 5 segundos, o comando.

Se ela acordar sem ninguém chamar, toque em **Ninguém chamou**. O próximo treino usa aquele som como exemplo do que ignorar.

Prefira uma palavra comprida e que ninguém diga à toa em casa. Deixe o celular perto de quem fala e longe da TV: o que mais atrapalha é a TV alta.

## Como funciona

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 260}}}%%
flowchart TB
    MIC["microfone<br/>Termux, som em 16 kHz"]
    ATR["Modelos prontos<br/>96 números a cada 80 ms"]
    PAL["Rede da palavra<br/>treinada com a sua voz"]
    COM["Rede dos comandos<br/>treinada com a sua voz"]
    TV["TV Roku<br/>porta 8060"]

    MIC --> ATR
    ATR --> PAL
    ATR --> COM
    PAL -->|acorda por 5 s| COM
    COM -->|comando| TV
```

Os modelos prontos são do [openWakeWord](https://github.com/dscripka/openWakeWord). Eles não conhecem a palavra nem os comandos: só descrevem o som em números fáceis de comparar. Quem decide são duas redes pequenas, treinadas no próprio celular.

| Arquivo | Papel |
| :--- | :--- |
| `termux/microfone.c` | Lê o microfone pelo AAudio e escreve o som na saída. |
| `escuta.rs` | Abre e fecha o microfone, grava os exemplos e acompanha a conversa. |
| `atributos.rs` | Passa o som pelos modelos prontos. |
| `detector.rs` | Decide quando acordar e qual comando foi dito. |
| `treino.rs` e `rede.rs` | Motor de treino. |
| `som.rs` | Acha a fala na gravação e simula salas, com eco e barulho. |
| `tv.rs` | Procura e comanda a TV. |
| `servidor.rs` e `pagina.html` | A página e os pedidos dela. |

## O treino

Doze gravações são pouco para uma rede aprender. O motor compensa assim:

- **Imagina a sua voz em outras situações.** Cada gravação da palavra vira 24 cenas, com ritmo, volume, eco e barulho sorteados. Cada gravação de comando vira 16.
- **Ouve muito do que não é a palavra.** São 82 minutos de português lido por várias pessoas, mais as palavras parecidas, o som da sala e as vezes em que acordou sem querer.
- **Insiste no que confunde.** Três vezes durante o treino, ele procura as falas comuns que mais enganam a rede e as repete.
- **Espera a frase acabar.** "Desliga" contém "liga". Por isso, o treino também mostra comandos pela metade e ensina que ainda não são resposta.
- **Faz a própria prova.** As gravações são divididas em quatro grupos, e cada um é testado por uma rede que não o ouviu. O resultado que a página mostra vem dessa prova.

A sensibilidade sai da mesma prova: é a maior com até uma ativação sem querer a cada duas horas de fala. O ajuste na página muda esse ponto.

## Medições

No celular, com microfone e TV de mentira e uma voz sintética:

| Medida | Resultado |
| :--- | :--- |
| Memória parada | 6,5 MB |
| Memória com a escuta ligada | 8,6 MB |
| Processador com a escuta ligada | 21% de um dos 8 núcleos |
| Treino da palavra, com 12 gravações | 28 s, com pico de 81 MB |
| Treino de 8 comandos, com 32 gravações | 99 s, com pico de 97 MB |
| Palavra seguida de comando, em silêncio | 24 de 24, e a TV recebeu exatamente os pedidos esperados |

No PC, pelo mesmo caminho e com duas vozes sintéticas, a conversa ao fundo mostra onde ela começa a falhar. As falas do teste ficaram fora do treino:

| Voz acima da conversa | Acordou com a palavra | Comandos certos | Comandos trocados |
| :--- | :--- | :--- | :--- |
| Sem conversa | 156 de 156 | 392 de 392 | 0 |
| 15 dB | 152 de 156 | 385 de 392 | 3 |
| 10 dB | 138 de 156 | | |
| 8 dB | | 304 de 392 | 10 |
| 5 dB | 97 de 156 | | |
| 0 dB, os dois no mesmo volume | 62 de 156 | | |

Ela não acordou com nenhuma das 180 palavras parecidas nem em 1,4 h de fala comum. Voz sintética é mais regular do que a de uma pessoa, então os números de casa podem ser piores.

## Quando o Android silencia o microfone

O Android só entrega som a um app que apareceu na tela depois que o serviço dele começou. Quando o Termux volta em segundo plano, o microfone abre sem erro, mas só entrega zeros.

A assistente percebe em menos de 2 s, avisa na página e cria o arquivo `~/.microfone-bloqueado`. O guardião vê o arquivo, mostra o Termux na tela por alguns segundos e deixa a tela como estava. É uma tentativa por bloqueio: se não resolver, o motivo é outro, como o botão de privacidade do microfone.

## Privacidade e segurança

- O microfone só fica aberto durante uma gravação, durante o som da sala ou com a escuta ligada. A escuta nasce desligada.
- Só viram arquivo as gravações que você manda fazer. Elas ficam na pasta `dados`, fechada para outros usuários, e a página não as devolve.
- O som da sala e as ativações sem querer são guardados como números, que não voltam a ser som.
- Não há senha. Quem está na rede de casa ou no Tailscale consegue abrir a página, ligar a escuta e comandar a TV.
- Outros sites abertos no navegador não conseguem dar ordens: os pedidos precisam de um cabeçalho que só a página envia, e o endereço precisa ser o do celular.
- Para a TV, só saem botões de uma lista fechada e códigos de aplicativos, e só para endereços da rede de casa.

## Decisões

| Decisão | Motivo |
| :--- | :--- |
| Modelos prontos para descrever o som e uma rede pequena para decidir | Treinar tudo do zero pediria milhares de gravações. Assim bastam 12, e o treino cabe no celular. |
| Comandos gravados, em vez de transcrever a fala | Usa menos de 10 MB de memória e funciona sem internet. Em troca, ela só entende o que foi ensinado. |
| Treinar no celular | As gravações não saem dele, e o PC pode ficar desligado. |
| Microfone em um programa separado, em C | O Ubuntu do proot não tem acesso ao áudio do Android. O programa roda como o Termux, e a assistente só lê a saída dele. |
| A mesma decisão ao vivo e nas medições | O código que decide é um só, então o teste mede o que acontece em casa. |
| Modelos fora do repositório | O openWakeWord publica os modelos com a licença CC BY-NC-SA 4.0, diferente da MIT daqui. O script de publicação baixa cada um da fonte e confere a soma. |

## Instalar

1. No PC, instale o [Rust](https://rustup.rs), como na [API de saúde](api-saude.md#publicar). No Termux, instale o compilador do programa do microfone:

   ```bash
   pkg install clang
   ```

2. Libere o microfone para o Termux:

   ```powershell
   adb shell pm grant com.termux android.permission.RECORD_AUDIO
   ```

3. Preencha `MINISERVER_VOZ` em `config\miniserver.env` e reenvie a configuração, como no passo 6 da [instalação](instalacao.md#6-copiar-os-scripts-e-a-configuração). Depois, reinicie o watchdog:

   ```powershell
   ssh moto-host 'kill $(cat ~/.watchdog.pid)'   # o guardião sobe outro em até 15 s
   ```

4. Publique:

   ```powershell
   .\pc\publicar-voz.ps1
   ```

   Na primeira vez, o script baixa os modelos e a base de fala [FLEURS](https://huggingface.co/datasets/google/fleurs) em português, publicada pelo Google com a licença CC BY 4.0. São 250 MB no PC, e só 22 MB vão para o celular. Depois, publicar leva cerca de 1 minuto. As gravações e os treinos não são tocados.

5. Na TV, abra Configurações > Sistema > Configurações avançadas do sistema > Controle por aplicativos móveis > Acesso à rede e escolha **Permissivo**. Com o acesso limitado, a TV pode recusar os comandos. Com ele permissivo, qualquer aparelho da rede consegue controlá-la.

Se o servidor já existia antes da assistente, reenvie também os scripts do celular, no mesmo passo 6, e troque o guardião pela versão nova. Os serviços não param:

```powershell
.\pc\religar-moto-server.ps1
```

## Testar no PC

```powershell
cd voz
cargo test
```

Os testes usam fala sintética criada pelo próprio código, um microfone e uma TV de mentira. Os que passam pelos modelos são pulados enquanto não existir a pasta `voz\modelos`, criada pelo `publicar-voz.ps1`.

Para medir o reconhecimento com gravações suas, em WAV mono de 16 kHz e 16 bits:

```powershell
cargo run --release --example avaliar modelos <pasta da palavra> 12 <pasta das parecidas> <pasta dos comandos>
```

## Limitações

- Aprende com as vozes gravadas. Para outra pessoa usar, grave a voz dela também.
- Com a TV no mesmo volume da voz, acorda em 4 de cada 10 tentativas.
- Não responde em voz alta. O que ela entendeu aparece só na página e na TV.
- Só controla TVs com Roku. Ligar a TV depende de ela manter a rede ativa em espera.
- Ainda não foi testada com a voz de uma pessoa nem comandando uma TV de verdade. No aparelho real, já confirmei o som do microfone com a tela apagada e a busca da TV na rede.

## Etapas

- [x] Motor de ativação
- [x] Motor de treino no celular
- [x] Controle da TV Roku
- [x] Página para ensinar e usar
- [x] Publicação com um comando
- [ ] Teste com voz e TV de verdade
- [ ] Som de resposta quando ela acorda
- [ ] Aplicativo próprio na TV
