package io.github.loselspt.miniserver.saude;

import static org.assertj.core.api.Assertions.assertThat;

import java.time.Duration;
import java.time.Instant;
import java.util.List;
import java.util.Optional;

import com.fasterxml.jackson.databind.ObjectMapper;
import io.github.loselspt.miniserver.saude.SaudeResponse.Bateria;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;

class LeitorBateriaTest {

    @Test
    void leABateriaNaTomada() {
        assertThat(ler("na-tomada")).contains(new Bateria(80, 31.4, "NOT_CHARGING", true));
    }

    @Test
    void leABateriaForaDaTomada() {
        assertThat(ler("fora-da-tomada")).contains(new Bateria(57, 28.0, "DISCHARGING", false));
    }

    @ParameterizedTest
    @ValueSource(strings = {"sem-resposta", "incompleta"})
    void respostaInvalidaViraLeituraIndisponivel(String caso) {
        assertThat(ler(caso)).isEmpty();
    }

    @Test
    void comandoTravadoNaoPrendeAChamada() {
        Instant inicio = Instant.now();

        assertThat(leitor(BateriaFalsa.comando("travada"), Duration.ofSeconds(1)).ler()).isEmpty();
        assertThat(Duration.between(inicio, Instant.now())).isLessThan(Duration.ofSeconds(10));
    }

    @Test
    void comandoInexistenteViraLeituraIndisponivel() {
        assertThat(leitor(List.of("comando-que-nao-existe"), Duration.ofSeconds(1)).ler()).isEmpty();
    }

    private static Optional<Bateria> ler(String caso) {
        return leitor(BateriaFalsa.comando(caso), Duration.ofSeconds(20)).ler();
    }

    private static LeitorBateria leitor(List<String> comando, Duration limite) {
        return new LeitorBateria(new ObjectMapper(), comando, limite);
    }
}
