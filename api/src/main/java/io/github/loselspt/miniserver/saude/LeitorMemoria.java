package io.github.loselspt.miniserver.saude;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Optional;

import io.github.loselspt.miniserver.saude.SaudeResponse.Memoria;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.stereotype.Component;

/**
 * Lê a memória em /proc/meminfo, que no proot é o arquivo real do Android.
 * Já /proc/loadavg, /proc/uptime e /proc/stat são cópias fixas criadas pelo proot-distro, e por isso não entram na API.
 */
@Component
class LeitorMemoria {

    private static final Logger log = LoggerFactory.getLogger(LeitorMemoria.class);

    private final Path arquivo;

    LeitorMemoria(@Value("${saude.memoria.arquivo}") Path arquivo) {
        this.arquivo = arquivo;
    }

    Optional<Memoria> ler() {
        try {
            List<String> linhas = Files.readAllLines(arquivo);
            return Optional.of(new Memoria(megabytes(linhas, "MemTotal:"), megabytes(linhas, "MemAvailable:")));
        } catch (IOException | IllegalArgumentException e) {
            log.warn("Memória indisponível: {}", e.toString());
            return Optional.empty();
        }
    }

    /** As linhas têm o formato "MemTotal:        3464688 kB". */
    private static long megabytes(List<String> linhas, String campo) {
        return linhas.stream()
                .filter(linha -> linha.startsWith(campo))
                .map(linha -> linha.replaceAll("\\D", ""))
                .mapToLong(Long::parseLong)
                .findFirst()
                .orElseThrow(() -> new IllegalArgumentException("falta " + campo)) / 1024;
    }
}
