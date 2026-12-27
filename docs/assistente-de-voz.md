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

Prefira uma palavra comprida e que ninguém diga à toa em casa. Deixe o celular perto de quem fala e longe da TV: o que mais atrapalha é a TV alta. Com muito barulho, diga a palavra e o comando em seguida, sem esperar a página mostrar que ela acordou.

## Como funciona

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 260}}}%%
flowchart TB
    MIC["microfone<br/>Termux, som em 16 kHz"]
    ATR["Modelos prontos<br/>96 números a cada 80 ms"]
    PAL["Redes da palavra<br/>treinadas com a sua voz"]
    COM["Redes dos comandos<br/>treinadas com a sua voz"]
    TV["TV Roku<br/>porta 8060"]

    MIC --> ATR
    ATR --> PAL
    ATR --> COM
    PAL -->|acorda por 5 s| COM
    COM -->|comando| TV
```

Os modelos prontos são do [openWakeWord](https://github.com/dscripka/openWakeWord). Eles não conhecem a palavra nem os comandos: só descrevem o som em números fáceis de comparar. Quem decide são redes pequenas, treinadas no próprio celular.

Com a TV alta, a palavra pode chegar pela metade. Quando a nota dela fica pouco abaixo do limite, a assistente desconfia: não mostra nada, mas presta atenção por quase 3 segundos. Se um comando claro vier nesse tempo, ela entende que era com ela e obedece. Se não vier, esquece.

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

- **Imagina a sua voz em outras situações.** Cada gravação da palavra vira 24 cenas, com ritmo, volume, eco e fundo sorteados. Cada gravação de comando vira 16. O fundo pode ser ruído, conversa, música ou conversa com música, até o volume da própria voz. O eco vai de quase nenhum ao de uma sala em que o som das paredes é mais forte do que a voz direta.
- **Ouve muito do que não é a palavra.** São 78 minutos de português lido por várias pessoas, com o mesmo eco das cenas, e 8 de música e de sala vazia. A isso se somam as palavras parecidas, o som da sua sala e as vezes em que acordou sem querer.
- **Insiste no que confunde.** Três vezes durante o treino, ele procura as falas comuns que mais enganam a rede e as repete.
- **Espera a frase acabar.** "Desliga" contém "liga". Por isso, o treino também mostra comandos pela metade e ensina que ainda não são resposta.
- **Faz a própria prova.** As gravações são divididas em quatro grupos, e cada um é testado por uma rede que não o ouviu. O resultado que a página mostra vem dessa prova.
- **Decide em grupo.** As quatro redes da prova não são jogadas fora. Elas se juntam à quinta, que ouviu todas as gravações, e vale a média das cinco. Como na prova cada uma responde sozinha, o uso real tende a ser um pouco melhor do que o resultado mostrado.

A sensibilidade sai da mesma prova. O treino procura a nota em que a fala comum faria a assistente desconfiar até 40 vezes por hora, e só acorda bem acima dela. Contar essas desconfianças, que são muitas, dá um ponto mais firme do que contar as poucas vezes em que ela acordaria. O ajuste na página muda esse ponto.

A música e o eco são inventados pelo próprio código, então o treino não depende de gravações de terceiros para isso.

## Medições

No celular, com microfone e TV de mentira e uma voz sintética:

| Medida | Resultado |
| :--- | :--- |
| Memória parada | 7 MB |
| Memória com a escuta ligada | 9,7 MB |
| Processador com a escuta ligada | 25% de um dos 8 núcleos |
| Treino da palavra, com 12 gravações | 32 s, com pico de 84 MB |
| Treino de 8 comandos, com 32 gravações | 104 s, com pico de 99 MB |
| Palavra seguida de comando, em silêncio | 24 de 24, e a TV recebeu exatamente os pedidos esperados |

No PC, medi a conversa inteira, a palavra seguida do comando, em salas simuladas. A voz sai de 1,2 a 4,5 m do celular, e a TV ou a música, de outro ponto da sala. As falas do teste ficaram fora do treino. Conversas em que ela acordou e entendeu o comando certo:

| Fundo | Primeira versão do motor | Versão atual |
| :--- | :--- | :--- |
| Silêncio | 83% | 99,7% |
| TV 10 dB abaixo da voz | 61% | 91% |
| TV 5 dB abaixo da voz | 43% | 79% |
| Música 5 dB abaixo da voz | 37% | 90% |
| Conversa e música, 5 dB abaixo da voz | 34% | 79% |

São cerca de 340 conversas diferentes por linha, com duas vozes sintéticas e 14 comandos, avaliadas em quatro treinos da primeira versão e oito da atual. O resto do placar:

| Medida | Primeira versão | Versão atual |
| :--- | :--- | :--- |
| Acordou com uma frase comum, sem a palavra | 2,4% das frases | 1,3% das frases |
| Obedeceu a algo que ninguém pediu | 5 em 1.520 frases | 0 em 3.040 frases |
| Acordou só com TV ou música | 2,3 vezes por hora | 1,3 vez por hora |
| Entendeu o comando errado | 2,0% das conversas | 2,0% das conversas |
| Obedeceu a um comando dito sem a palavra | 1,0% | 1,5% |

A última linha piorou um pouco: é o preço de prestar atenção na dúvida.

As opções do motor foram escolhidas olhando essa prova, o que favorece a versão atual. Por isso, repeti a comparação com o [avaliador do projeto](#testar-no-pc), que usa outras cenas: eco mais forte e uma conversa sem pausas ao fundo. O ganho continua, mas é menor:

| Voz acima da conversa | Primeira versão | Versão atual |
| :--- | :--- | :--- |
| Sem conversa | 377 de 392 | 391 de 392 |
| 15 dB | 335 de 392 | 373 de 392 |
| 8 dB | 219 de 392 | 271 de 392 |

Nas duas versões, nenhuma das 180 palavras parecidas a acordou. Voz sintética é mais regular do que a de uma pessoa, então os números de casa podem ser piores.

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
| Cinco redes pequenas em vez de uma maior | A média delas erra menos, e uma rede com o dobro do tamanho não ajudou. Nenhuma é treinada só para isso: quatro já existiam para a prova. |
| Desconfiar em silêncio em vez de baixar o limite | Na primeira prova, 9 conversas a mais em cada 100 deram certo, sem acordar mais vezes à toa. |
| Um comando logo no começo não confirma a desconfiança | "Volta pro início" pode soar como a palavra e, em seguida, como o comando. Entre os dois precisa caber o tempo de falar. |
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

   Na primeira vez, o script baixa os modelos e a base de fala [FLEURS](https://huggingface.co/datasets/google/fleurs) em português, publicada pelo Google com a licença CC BY 4.0. São 250 MB no PC, e só 22 MB vão para o celular. Depois, publicar leva cerca de 1 minuto. As gravações não são tocadas. Se a versão nova mudar o jeito de treinar, a página pede outro treino, com as mesmas gravações.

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
- Com a TV no mesmo volume da voz, acorda em 4 a 5 de cada 10 tentativas.
- Não responde em voz alta. O que ela entendeu aparece só na página e na TV.
- Só controla TVs com Roku. Ligar a TV depende de ela manter a rede ativa em espera.
- Ainda não foi testada com a voz de uma pessoa nem comandando uma TV de verdade. No aparelho real, já confirmei o som do microfone com a tela apagada e a busca da TV na rede.

## Etapas

- [x] Motor de ativação
- [x] Motor de treino no celular
- [x] Controle da TV Roku
- [x] Página para ensinar e usar
- [x] Publicação com um comando
- [x] Motor mais resistente a eco, música e TV alta
- [ ] Teste com voz e TV de verdade
- [ ] Som de resposta quando ela acorda
- [ ] Aplicativo próprio na TV
