package io.github.loselspt.miniserver.saude;

import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.content;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.jsonPath;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

import org.junit.jupiter.api.Test;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.autoconfigure.web.servlet.AutoConfigureMockMvc;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.test.context.DynamicPropertyRegistry;
import org.springframework.test.context.DynamicPropertySource;
import org.springframework.test.web.servlet.MockMvc;

/** Sobe a aplicação inteira, trocando só o comando da bateria e o arquivo da memória. */
@SpringBootTest
@AutoConfigureMockMvc
class SaudeApiTest {

    @Autowired
    private MockMvc mvc;

    @DynamicPropertySource
    static void sensoresFalsos(DynamicPropertyRegistry propriedades) {
        propriedades.add("saude.bateria.comando", () -> String.join(",", BateriaFalsa.comando("na-tomada")));
        propriedades.add("saude.memoria.arquivo", () -> "src/test/resources/meminfo");
    }

    @Test
    void devolveBateriaTemperaturaEMemoria() throws Exception {
        mvc.perform(get("/saude"))
                .andExpect(status().isOk())
                .andExpect(jsonPath("$.medidoEm").isString())
                .andExpect(content().json("""
                        {
                          "bateria": {"percentual": 80, "temperaturaCelsius": 31.4, "estado": "NOT_CHARGING", "naTomada": true},
                          "memoria": {"totalMb": 3383, "disponivelMb": 1418}
                        }
                        """));
    }
}
