# Controle do celular pela rede local

O SSH cobre o servidor. Para ver e controlar a **tela** do celular pelo PC, o caminho testado é o [scrcpy](https://github.com/Genymobile/scrcpy) sobre ADB por Wi-Fi, sem root.

## Ligar o ADB por Wi-Fi

O cabo USB só é necessário neste momento. Troque `PORTA` pelo valor de `MINISERVER_ADB_PORT`:

```powershell
adb tcpip PORTA
adb connect 192.0.2.10:PORTA
```

> O `adb tcpip` reinicia o `adbd`, e os serviços caem junto com ele. No teste, o `start-guard.sh` os religou cerca de 1 min e meio depois.

## Abrir a tela

```powershell
scrcpy -s 192.0.2.10:PORTA --window-title "Moto G35 Server" --stay-awake --turn-screen-off
```

O PC passa a controlar o celular com mouse e teclado. A tela do aparelho fica apagada, o que economiza bateria. Também dá para enviar arquivos arrastando-os para a janela.

## O que não funciona sem root

| Tentativa | Resultado |
| :--- | :--- |
| Ligar o ADB por Wi-Fi de dentro do celular, pelo Shizuku | `setprop service.adb.tcp.port` e `ctl.restart adbd` são negados |
| Manter o ADB por Wi-Fi ligado após um reinício | O modo TCP se perde no boot |

## Depois de um reinício

O ADB por Wi-Fi só volta com o cabo USB conectado. Se o servidor estiver fora do ar e o cabo estiver ligado, o `autoreligar.ps1` reativa o ADB por Wi-Fi antes de religar o guardião.

## Segurança

Com o ADB por Wi-Fi ligado, qualquer dispositivo da rede pode tentar conectar. O Android só aceita chaves autorizadas na tela do aparelho, mas o ideal é usar esse modo apenas em rede confiável. Para desligar, rode `adb usb`.

## Alternativa avaliada

O KDE Connect transfere arquivos, notificações e área de transferência entre celular e PC sem usar ADB. Ele não foi testado neste projeto.
