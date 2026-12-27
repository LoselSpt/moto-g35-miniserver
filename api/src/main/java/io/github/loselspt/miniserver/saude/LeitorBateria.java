package io.github.loselspt.miniserver.saude;

import java.io.IOException;
import java.time.Duration;
import java.util.List;
import java.util.Optional;
import java.util.concurrent.TimeUnit;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import io.github.loselspt.miniserver.saude.SaudeResponse.Bateria;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.stereotype.Component;

/** Lê a bateria pelo Termux:API, porque sem root o Android não libera /sys/class/power_supply. */
@Component
class LeitorBateria {

    private static final Logger log = LoggerFactory.getLogger(LeitorBateria.class);

    private final ObjectMapper json;
    private final List<String> comando;
    private final Duration limite;

    LeitorBateria(ObjectMapper json,
                  @Value("${saude.bateria.comando}") List<String> comando,
                  @Value("${saude.bateria.limite}") Duration limite) {
        this.json = json;
        this.comando = comando;
        this.limite = limite;
    }

    Optional<Bateria> ler() {
        Process processo = null;
        try {
            processo = new ProcessBuilder(comando).redirectError(ProcessBuilder.Redirect.DISCARD).start();
            // A saída tem menos de 1 KB e cabe no buffer do pipe, então dá para esperar o fim antes de ler.
            if (!processo.waitFor(limite.toMillis(), TimeUnit.MILLISECONDS)) {
                log.warn("Bateria indisponível: o Termux:API não respondeu em {} s", limite.toSeconds());
                return Optional.empty();
            }
            return Optional.of(converter(json.readTree(processo.getInputStream())));
        } catch (IOException | IllegalArgumentException e) {
            log.warn("Bateria indisponível: {}", e.toString());
            return Optional.empty();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return Optional.empty();
        } finally {
            encerrar(processo);
        }
    }

    private static Bateria converter(JsonNode leitura) {
        return new Bateria(
                leitura.required("percentage").asInt(),
                leitura.required("temperature").asDouble(),
                leitura.required("status").asText(),
                !"UNPLUGGED".equals(leitura.required("plugged").asText()));
    }

    /** O comando é um script que abre outro processo. Sem encerrar os filhos, uma leitura travada ficaria presa no celular. */
    private static void encerrar(Process processo) {
        if (processo != null && processo.isAlive()) {
            processo.descendants().forEach(ProcessHandle::destroyForcibly);
            processo.destroyForcibly();
        }
    }
}
