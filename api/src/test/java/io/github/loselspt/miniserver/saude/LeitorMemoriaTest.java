package io.github.loselspt.miniserver.saude;

import static org.assertj.core.api.Assertions.assertThat;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

import io.github.loselspt.miniserver.saude.SaudeResponse.Memoria;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class LeitorMemoriaTest {

    @Test
    void converteOMeminfoParaMegabytes() {
        assertThat(new LeitorMemoria(Path.of("src/test/resources/meminfo")).ler()).contains(new Memoria(3383, 1418));
    }

    @Test
    void arquivoAusenteViraLeituraIndisponivel(@TempDir Path pasta) {
        assertThat(new LeitorMemoria(pasta.resolve("nao-existe")).ler()).isEmpty();
    }

    @Test
    void campoAusenteViraLeituraIndisponivel(@TempDir Path pasta) throws IOException {
        Path arquivo = Files.writeString(pasta.resolve("meminfo"), "MemTotal:        3464688 kB\n");

        assertThat(new LeitorMemoria(arquivo).ler()).isEmpty();
    }
}
