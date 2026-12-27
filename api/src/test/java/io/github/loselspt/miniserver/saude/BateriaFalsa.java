package io.github.loselspt.miniserver.saude;

import java.net.URISyntaxException;
import java.nio.file.Path;
import java.util.List;

/** Faz o papel do termux-battery-status nos testes, em qualquer sistema. */
class BateriaFalsa {

    static final String NA_TOMADA = """
            {"present": true, "health": "GOOD", "plugged": "PLUGGED_AC", "status": "NOT_CHARGING", "temperature": 31.4, "percentage": 80}
            """;
    static final String FORA_DA_TOMADA = """
            {"present": true, "health": "GOOD", "plugged": "UNPLUGGED", "status": "DISCHARGING", "temperature": 28.0, "percentage": 57}
            """;

    public static void main(String[] args) throws InterruptedException {
        switch (args[0]) {
            case "na-tomada" -> System.out.print(NA_TOMADA);
            case "fora-da-tomada" -> System.out.print(FORA_DA_TOMADA);
            case "incompleta" -> System.out.print("{\"percentage\": 80}");
            case "sem-resposta" -> { }
            case "travada" -> Thread.sleep(60_000);
            default -> throw new IllegalArgumentException(args[0]);
        }
    }

    static List<String> comando(String caso) {
        try {
            Path java = Path.of(System.getProperty("java.home"), "bin", "java");
            Path classes = Path.of(BateriaFalsa.class.getProtectionDomain().getCodeSource().getLocation().toURI());
            return List.of(java.toString(), "-cp", classes.toString(), BateriaFalsa.class.getName(), caso);
        } catch (URISyntaxException e) {
            throw new IllegalStateException(e);
        }
    }
}
