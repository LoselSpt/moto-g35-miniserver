# Controle do celular pela rede local

O SSH cobre o servidor. Para ver e controlar a **tela** do celular pelo PC, o caminho testado é o [scrcpy](https://github.com/Genymobile/scrcpy) sobre ADB por Wi-Fi, sem root.

## Ligar o ADB por Wi-Fi

O cabo USB só é necessário neste momento:

```powershell
adb tcpip 5555
adb connect 192.0.2.10:5555
```

> O `adb tcpip` reinicia o `adbd`, e os serviços caem junto com ele. No teste, o `start-guard.sh` os religou cerca de 1 min e meio depois.

## Abrir a tela

```powershell
scrcpy -s 192.0.2.10:5555 --window-title "Moto G35 Server" --stay-awake --turn-screen-off
```

O PC passa a controlar o celular com mouse e teclado. A tela do aparelho fica apagada, o que economiza bateria. Também dá para enviar arquivos arrastando-os para a janela.

## O que não funciona sem root

| Tentativa | Resultado |
| :--- | :--- |
| Ligar a porta 5555 de dentro do celular, pelo Shizuku | `setprop service.adb.tcp.port` e `ctl.restart adbd` são negados |
| Manter a porta 5555 ligada após um reinício | O modo TCP se perde no boot |

## Depois de um reinício

A porta 5555 só volta com o cabo USB conectado. Se o servidor estiver fora do ar e o cabo estiver ligado, o `autoreligar.ps1` reativa o ADB por Wi-Fi antes de religar o guardião.

## Segurança

Com a porta 5555 aberta, qualquer dispositivo da rede pode tentar conectar. O Android só aceita chaves autorizadas na tela do aparelho, mas o ideal é usar esse modo apenas em rede confiável. Para desligar, rode `adb usb`.

## Alternativa avaliada

O KDE Connect transfere arquivos, notificações e área de transferência entre celular e PC sem usar ADB. Ele não foi testado neste projeto.
