package io.github.loselspt.miniserver.saude;

import java.time.Instant;

/** Corpo do GET /saude. A medida que não puder ser lida vem como null, sem derrubar a outra. */
public record SaudeResponse(Instant medidoEm, Bateria bateria, Memoria memoria) {

    public record Bateria(int percentual, double temperaturaCelsius, String estado, boolean naTomada) {
    }

    public record Memoria(long totalMb, long disponivelMb) {
    }
}
