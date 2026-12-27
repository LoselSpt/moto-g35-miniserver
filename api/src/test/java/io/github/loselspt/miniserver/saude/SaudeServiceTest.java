package io.github.loselspt.miniserver.saude;

import static org.assertj.core.api.Assertions.assertThat;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.times;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.when;

import java.time.Clock;
import java.time.Instant;
import java.util.Optional;

import io.github.loselspt.miniserver.saude.SaudeResponse.Bateria;
import io.github.loselspt.miniserver.saude.SaudeResponse.Memoria;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

class SaudeServiceTest {

    private static final Instant INICIO = Instant.parse("2026-01-01T12:00:00Z");
    private static final Bateria BATERIA = new Bateria(80, 31.4, "NOT_CHARGING", true);
    private static final Memoria MEMORIA = new Memoria(3383, 1418);

    private final LeitorBateria leitorBateria = mock(LeitorBateria.class);
    private final LeitorMemoria leitorMemoria = mock(LeitorMemoria.class);
    private final Clock relogio = mock(Clock.class);
    private final SaudeService saudeService = new SaudeService(leitorBateria, leitorMemoria, relogio);

    @BeforeEach
    void sensoresRespondendo() {
        when(relogio.instant()).thenReturn(INICIO);
        when(leitorBateria.ler()).thenReturn(Optional.of(BATERIA));
        when(leitorMemoria.ler()).thenReturn(Optional.of(MEMORIA));
    }

    @Test
    void reaproveitaALeituraRecente() {
        SaudeResponse primeira = saudeService.atual();
        when(relogio.instant()).thenReturn(INICIO.plusSeconds(29));

        assertThat(saudeService.atual()).isSameAs(primeira);
        verify(leitorBateria, times(1)).ler();
    }

    @Test
    void leDeNovoDepoisDe30Segundos() {
        saudeService.atual();
        when(relogio.instant()).thenReturn(INICIO.plusSeconds(30));

        assertThat(saudeService.atual().medidoEm()).isEqualTo(INICIO.plusSeconds(30));
        verify(leitorBateria, times(2)).ler();
    }

    @Test
    void falhaNaBateriaNaoEscondeAMemoria() {
        when(leitorBateria.ler()).thenReturn(Optional.empty());

        assertThat(saudeService.atual()).isEqualTo(new SaudeResponse(INICIO, null, MEMORIA));
    }
}
