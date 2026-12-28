# Assistente de voz

Uma assistente que acorda com a palavra que você escolher, aprende com a sua voz e controla uma TV Roku. Tudo é ouvido e entendido dentro do celular: o som não sai dele, e não há conta nem serviço na nuvem.

Ela não conversa. Atende pedidos para a TV:

| Depois da palavra, diga | O que acontece |
| :--- | :--- |
| "abaixa o volume" | É um comando que você gravou. Ela obedece assim que a frase termina. |
| "desliga a TV" | Abrir um aplicativo ou desligar a TV por engano incomoda, então ela confere o texto antes. Leva uns 2 segundos e vale até sem gravação. |
| "pesquisa receita de bolo no YouTube" | Abre o YouTube na TV, digita a pesquisa e mostra os resultados. |
| "toca Coldplay" | Abre o Spotify da TV no link que você guardou com esse nome. Sem o link, pesquisa no YouTube. |

A página também aceita o pedido por escrito. Um dos botões só mostra o que ela entendeu, sem mexer na TV.

## Ensinar

Abra `http://IP_DO_CELULAR:PORTA` no navegador, com a porta definida em `MINISERVER_VOZ_PORT`. A página segue esta ordem:

| Passo | O que fazer | Para quê |
| :--- | :--- | :--- |
| 1. Palavra | 12 gravações de 3 s, cada uma de um jeito | Aprender como você a diz |
| 2. Palavras parecidas | 8 palavras, que a página sugere | Não acordar com elas |
| 3. Som da sala | De 10 min a 1 h com a TV ligada | Ignorar o barulho da casa |
| 4. Treinar a palavra | Esperar cerca de meio minuto | Ver quantas falas ela reconhece |
| 5. Comandos | Gravar cada frase 4 vezes e treinar | Atender na hora, sem esperar pelo texto |
| 6. Pedidos livres | Nada, já vem ligado | Entender frases que ninguém gravou |
| 7. TV | Procurar na rede | Saber para onde mandar os pedidos |
| 8. Músicas do Spotify | Colar o link de um artista, álbum, playlist ou música | Tocar pelo nome |

Depois, ligue a escuta no topo da página. Diga a palavra e, em até 5 segundos, o pedido. A TV fica sem som enquanto você fala.

Se ela acordar sem ninguém chamar, toque em **Ninguém chamou**. O próximo treino usa aquele som como exemplo do que ignorar.

Prefira uma palavra comprida e que ninguém diga à toa em casa. Deixe o celular perto de quem fala e longe da TV: o que mais atrapalha é a TV alta. Com muito barulho, diga a palavra e o pedido em seguida, sem esperar a página mostrar que ela acordou.

Nomes estrangeiros podem sair escritos de outro jeito. Se ela não reconhecer um, veja na página o que ela escreveu e guarde o mesmo link de novo, com aquele nome.

## Como funciona

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 260}}}%%
flowchart TB
    MIC["microfone<br/>Termux, som em 16 kHz"]
    ATR["Modelos prontos<br/>96 números a cada 80 ms"]
    PAL["Redes da palavra<br/>treinadas com a sua voz"]
    COM["Redes dos comandos<br/>treinadas com a sua voz"]
    ESC["Modelo que escreve a fala<br/>abre ao acordar e fecha em seguida"]
    INT["Entende o pedido<br/>compara frases e nomes pelo som"]
    TV["TV Roku<br/>porta 8060"]

    MIC --> ATR
    ATR --> PAL
    ATR --> COM
    PAL -->|acorda por 5 s| COM
    PAL -->|acorda| ESC
    COM -->|comando gravado| TV
    ESC -->|texto| INT
    INT -->|qualquer outro pedido| TV
```

Os modelos prontos são do [openWakeWord](https://github.com/dscripka/openWakeWord). Eles não conhecem a palavra nem os comandos: só descrevem o som em números fáceis de comparar. Quem decide são redes pequenas, treinadas no próprio celular.

Com a TV alta, a palavra pode chegar pela metade. Quando a nota dela fica pouco abaixo do limite, a assistente desconfia: não mostra nada, mas presta atenção por quase 3 segundos. Se um comando claro vier nesse tempo, ela entende que era com ela e obedece. Se não vier, esquece.

### Pedidos livres

Escrever qualquer frase exige um modelo bem maior do que os outros. Aberto, ele ocupa uns 160 MB, e não faria sentido deixar isso preso o dia inteiro em um celular de 4 GB. Por isso ele só existe enquanto alguém fala:

1. Quando acorda, a assistente abre o modelo em outro processo e tira o som da TV.
2. A pessoa faz o pedido, que termina com quase 1 segundo de silêncio. Nesse tempo, o modelo acaba de abrir.
3. O modelo escreve o pedido, o processo termina e a memória volta inteira para o sistema.
4. A assistente procura no texto um comando da lista, uma música guardada ou uma pesquisa. Depois devolve o som e manda a ordem para a TV.

Com menos de 500 MB livres, o modelo nem abre. Se a memória acabar no meio do caminho, o Linux fecha esse processo primeiro, e a escuta e os outros serviços continuam.

O modelo escreve como soa: "Coldplay" vira "codeplay". Por isso a comparação é pelo som, e trocar uma letra por outra de som vizinho pesa pouco.

Um comando gravado que só aperta um botão, como os de volume, não espera por nada disso.

| Arquivo | Papel |
| :--- | :--- |
| `termux/microfone.c` | Lê o microfone pelo AAudio e escreve o som na saída. |
| `escuta.rs` | Abre e fecha o microfone, grava os exemplos e acompanha a conversa. |
| `atributos.rs` | Passa o som pelos modelos prontos. |
| `detector.rs` | Decide quando acordar e qual comando gravado foi dito. |
| `fala.rs` | Percebe quando a pessoa terminou de falar. |
| `escriba.rs` e `transcricao.rs` | Abrem o modelo em outro processo e escrevem o pedido. |
| `intencao.rs` | Descobre no texto o que a pessoa pediu. |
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

No celular, com microfone e TV de mentira e voz sintética:

| Medida | Resultado |
| :--- | :--- |
| Memória com a escuta ligada | 11 MB |
| Processador com a escuta ligada | 25% de um dos 8 núcleos |
| Memória do modelo que escreve, só durante o pedido | Até 183 MB |
| Do fim da fala até a ordem chegar à TV | 0,1 a 0,6 s nos comandos gravados de volume e de pausa, 1,4 a 2,2 s nos outros pedidos |
| Treino da palavra, com 12 gravações | 32 s, com pico de 84 MB |
| Treino de 8 comandos, com 32 gravações | 104 s, com pico de 99 MB |
| Palavra seguida de comando gravado, em silêncio | 24 de 24 atendidos, e a TV recebeu exatamente os pedidos esperados |
| Pedidos de todo tipo, com a TV falando 10 dB abaixo da voz | 21 de 25 atendidos na primeira tentativa |

Nos quatro erros, ela não acordou duas vezes, abriu o YouTube sem pesquisar em uma e pesquisou "thimaia" no lugar de "Tim Maia" na outra.

Também medi só a parte de entender o texto, com 240 pedidos ditos por duas vozes sintéticas e transcritos pelo celular. A lista de músicas tinha 80 artistas:

| Som | Artista certo | Pesquisa certa |
| :--- | :--- | :--- |
| Limpo | 51 de 56 | 24 de 24 |
| Sala com eco | 46 de 56 | 23 de 24 |
| Sala com eco e música 10 dB abaixo da voz | 44 de 56 | 22 de 24 |

Uma pesquisa conta como certa quando a maioria das palavras saiu igual: "gameplay de Valorant" virou "gameplay de valora", e o YouTube costuma entender. Nenhum pedido virou outro artista da lista. Os que mais falharam foram Arctic Monkeys, Queen, The Weeknd e Beyoncé.

### O motor da palavra e dos comandos gravados

No PC e com os pedidos livres desligados, medi a conversa inteira, a palavra seguida do comando, em salas simuladas. A voz sai de 1,2 a 4,5 m do celular, e a TV ou a música, de outro ponto da sala. As falas do teste ficaram fora do treino. Conversas em que ela acordou e entendeu o comando certo:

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
- O som de um pedido fica só na memória e some depois de transcrito. O texto de uma pesquisa sai do celular: ele é digitado no YouTube da TV, como se alguém usasse o controle.
- A página mostra os últimos 20 pedidos até a assistente reiniciar. O que ela ouviu e não entendeu só aparece se você ligar essa opção.
- O som da sala e as ativações sem querer são guardados como números, que não voltam a ser som.
- Não há senha. Quem está na rede de casa ou no Tailscale consegue abrir a página, ver esses pedidos, ligar a escuta e comandar a TV.
- Outros sites abertos no navegador não conseguem dar ordens: os pedidos precisam de um cabeçalho que só a página envia, e o endereço precisa ser o do celular.
- Para a TV, só saem botões de uma lista fechada, o texto das pesquisas, códigos de aplicativos e links do Spotify, e só para endereços da rede de casa.

## Decisões

| Decisão | Motivo |
| :--- | :--- |
| Modelos prontos para descrever o som e uma rede pequena para decidir | Treinar tudo do zero pediria milhares de gravações. Assim bastam 12, e o treino cabe no celular. |
| Manter os comandos gravados, mesmo com a transcrição | Volume e pausa pedem resposta na hora, e eles funcionam mesmo sem memória para abrir o modelo. |
| Transcrever em um processo separado, que abre e fecha | A memória do modelo volta inteira para o sistema. Se faltar, é esse processo que o Linux fecha, e não o servidor. |
| Um modelo só de português do Brasil | Pesa 135 MB, abre enquanto a pessoa fala e escreve 5 segundos de fala em cerca de 1. |
| Tirar o som da TV ao acordar | O que mais atrapalha a transcrição é a própria TV. |
| Transcrever só a partir de meio segundo antes de acordar | Com 2 segundos, a conversa da TV entrava no pedido. Nas mesmas 24 gravações, os artistas reconhecidos passaram de 9 para 20. |
| Links do Spotify em vez da API | A [política para desenvolvedores do Spotify](https://developer.spotify.com/policy) que vale a partir de 7 de janeiro de 2027 proíbe assistentes e controle por voz em programas que usam a plataforma deles. Aqui, é a TV que abre um link comum, sem API, cadastro nem chave guardada. |
| Digitar a pesquisa no YouTube | Não achei um jeito documentado de abrir o aplicativo da TV já em uma pesquisa. A assistente usa os botões do controle, com pausas, porque ele não avisa quando uma tela fica pronta. |
| Treinar no celular | As gravações não saem dele, e o PC pode ficar desligado. |
| Microfone em um programa separado, em C | O Ubuntu do proot não tem acesso ao áudio do Android. O programa roda como o Termux, e a assistente só lê a saída dele. |
| Cinco redes pequenas em vez de uma maior | A média delas erra menos, e uma rede com o dobro do tamanho não ajudou. Nenhuma é treinada só para isso: quatro já existiam para a prova. |
| Desconfiar em silêncio em vez de baixar o limite | Na primeira prova, 9 conversas a mais em cada 100 deram certo, sem acordar mais vezes à toa. |
| Um comando logo no começo não confirma a desconfiança | "Volta pro início" pode soar como a palavra e, em seguida, como o comando. Entre os dois precisa caber o tempo de falar. |
| A mesma decisão ao vivo e nas medições | O código que decide é um só, então o teste mede o que acontece em casa. |
| Modelos fora do repositório | As licenças são diferentes da MIT daqui e não permitem uso comercial: CC BY-NC-SA 4.0 nos do openWakeWord e CC BY-NC 4.0 no [FastConformer da NVIDIA](https://huggingface.co/nvidia/stt_pt_fastconformer_hybrid_large_pc), que escreve a fala. O script de publicação baixa cada um e confere a soma. |

## Instalar

1. No PC, instale o [Rust](https://rustup.rs), como na [API de saúde](api-saude.md#publicar). No Termux, instale o compilador do programa do microfone:

   ```bash
   pkg install clang
   ```

2. Libere o microfone para o Termux:

   ```powershell
   adb shell pm grant com.termux android.permission.RECORD_AUDIO
   ```

3. Preencha `MINISERVER_VOZ` e `MINISERVER_VOZ_PORT` em `config\miniserver.env` e reenvie a configuração, como no passo 6 da [instalação](instalacao.md#6-copiar-os-scripts-e-a-configuração). Depois, reinicie o watchdog:

   ```powershell
   ssh moto-host 'kill $(cat ~/.watchdog.pid)'   # o guardião sobe outro em até 15 s
   ```

4. Publique:

   ```powershell
   .\pc\publicar-voz.ps1
   ```

   Na primeira vez, o script baixa os modelos e a base de fala [FLEURS](https://huggingface.co/datasets/google/fleurs) em português, publicada pelo Google com a licença CC BY 4.0. São 360 MB no PC, e 157 MB vão para o celular. Depois, publicar leva cerca de 1 minuto. As gravações não são tocadas. Se a versão nova mudar o jeito de treinar, a página pede outro treino, com as mesmas gravações.

5. Na TV, abra Configurações > Sistema > Configurações avançadas do sistema > Controle por aplicativos móveis > Acesso à rede e escolha **Permissivo**. Com o acesso limitado, a TV pode recusar os comandos. Com ele permissivo, qualquer aparelho da rede consegue controlá-la.

6. Para pedir vídeos e músicas, deixe o YouTube e o Spotify instalados na TV, já com a sua conta. A assistente não vê nem guarda essas contas.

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
- Entende um pedido por vez e não responde em voz alta. O que ela entendeu aparece só na página e na TV.
- O Spotify só toca o que tiver um link guardado. O resto vira pesquisa no YouTube.
- A pesquisa no YouTube leva uns 20 segundos e conta com as telas de sempre do aplicativo. Se o menu mudar ou a TV estiver lenta, o texto pode ir para o lugar errado.
- Só controla TVs com Roku. Ligar a TV depende de ela manter a rede ativa em espera.
- Os comandos gravados e a pesquisa no YouTube já funcionaram com voz e TV de verdade. Do Spotify, uma playlist e um artista abriram e tocaram sozinhos na TV, pelo botão da página. Falta conferir álbum, música e o pedido do Spotify com voz de verdade.

## Etapas

- [x] Motor de ativação
- [x] Motor de treino no celular
- [x] Controle da TV Roku
- [x] Página para ensinar e usar
- [x] Publicação com um comando
- [x] Motor mais resistente a eco, música e TV alta
- [x] Comandos gravados com voz e TV de verdade
- [x] Pedidos livres, pesquisa no YouTube e links do Spotify
- [x] Pesquisa no YouTube e links do Spotify em uma TV de verdade
- [ ] Som de resposta quando ela acorda
- [ ] Aplicativo próprio na TV
