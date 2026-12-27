// Lê o microfone do celular e escreve o som cru na saída padrão: 16 kHz, mono, 16 bits.
// Quem chama decide o que fazer com o som; aqui nada é gravado.
#include <aaudio/AAudio.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>

#define TAXA 16000
#define BLOCO 1280 // 80 ms
#define ESPERA 2000000000LL // 2 s

static int falha(const char *etapa, aaudio_result_t erro) {
    fprintf(stderr, "microfone: %s: %s\n", etapa, AAudio_convertResultToText(erro));
    return 1;
}

int main(void) {
    AAudioStreamBuilder *opcoes;
    AAudioStream *som;
    aaudio_result_t r;

    signal(SIGPIPE, SIG_IGN);
    if ((r = AAudio_createStreamBuilder(&opcoes)) != AAUDIO_OK) return falha("criar", r);
    AAudioStreamBuilder_setDirection(opcoes, AAUDIO_DIRECTION_INPUT);
    AAudioStreamBuilder_setFormat(opcoes, AAUDIO_FORMAT_PCM_I16);
    AAudioStreamBuilder_setSampleRate(opcoes, TAXA);
    AAudioStreamBuilder_setChannelCount(opcoes, 1);
    AAudioStreamBuilder_setInputPreset(opcoes, AAUDIO_INPUT_PRESET_VOICE_RECOGNITION);
    r = AAudioStreamBuilder_openStream(opcoes, &som);
    AAudioStreamBuilder_delete(opcoes);
    if (r != AAUDIO_OK) return falha("abrir", r);
    if ((r = AAudioStream_requestStart(som)) != AAUDIO_OK) return falha("iniciar", r);

    int16_t bloco[BLOCO];
    for (;;) {
        r = AAudioStream_read(som, bloco, BLOCO, ESPERA);
        if (r < 0) return falha("ler", r);
        if (r == 0) return falha("ler", AAUDIO_ERROR_TIMEOUT);

        const char *resto = (const char *)bloco;
        size_t falta = (size_t)r * sizeof bloco[0];
        while (falta > 0) {
            ssize_t n = write(STDOUT_FILENO, resto, falta);
            if (n <= 0) { // quem lia foi embora
                AAudioStream_close(som);
                return 0;
            }
            resto += n;
            falta -= (size_t)n;
        }
    }
}
