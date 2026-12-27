package io.github.loselspt.miniserver.saude;

import java.time.Clock;
import java.time.Duration;
import java.time.temporal.ChronoUnit;

import org.springframework.stereotype.Service;

@Service
class SaudeService {

    /** Ler a bateria leva segundos e abre um processo. Reaproveitar a leitura impede que várias chamadas pesem no celular. */
    static final Duration VALIDADE = Duration.ofSeconds(30);

    private final LeitorBateria leitorBateria;
    private final LeitorMemoria leitorMemoria;
    private final Clock relogio;
    private SaudeResponse ultima;

    SaudeService(LeitorBateria leitorBateria, LeitorMemoria leitorMemoria, Clock relogio) {
        this.leitorBateria = leitorBateria;
        this.leitorMemoria = leitorMemoria;
        this.relogio = relogio;
    }

    synchronized SaudeResponse atual() {
        if (ultima == null || !relogio.instant().isBefore(ultima.medidoEm().plus(VALIDADE))) {
            var bateria = leitorBateria.ler().orElse(null);
            var memoria = leitorMemoria.ler().orElse(null);
            ultima = new SaudeResponse(relogio.instant().truncatedTo(ChronoUnit.SECONDS), bateria, memoria);
        }
        return ultima;
    }
}
