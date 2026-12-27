package io.github.loselspt.miniserver.saude;

import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RestController;

@RestController
class SaudeController {

    private final SaudeService saudeService;

    SaudeController(SaudeService saudeService) {
        this.saudeService = saudeService;
    }

    @GetMapping("/saude")
    SaudeResponse saude() {
        return saudeService.atual();
    }
}
