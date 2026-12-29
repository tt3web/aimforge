// Translation of preset validation messages (src/schemas validatePreset).
// The messages stay English in the schema layer because tests and the Rust
// backend share that wording; the UI renders them through this mapper so the
// pt-BR interface never shows an English sentence.
import { getLanguage } from "./index";

interface Rule {
  pattern: RegExp;
  pt: (...groups: string[]) => string;
}

const RULES: Rule[] = [
  { pattern: /^Duplicate signature id "(.*)"$/, pt: (id) => `ID de assinatura duplicado: "${id}"` },
  { pattern: /^RIP-relative signature needs a displacement offset$/, pt: () => "Assinatura RIP-relativa precisa de um deslocamento (xref)" },
  { pattern: /^Disp32 at (\d+) overruns the (\d+)-byte pattern$/, pt: (at, len) => `O disp32 em ${at} passa do padrão de ${len} bytes` },
  { pattern: /^Duplicate chain id "(.*)"$/, pt: (id) => `ID de chain duplicado: "${id}"` },
  { pattern: /^Signature "(.*)" is not in this sigset$/, pt: (id) => `A assinatura "${id}" não está neste conjunto` },
  { pattern: /^Only the entityList chain can set countOffset\/maxSlots$/, pt: () => "Somente a chain entityList pode definir countOffset/maxSlots" },
  { pattern: /^maxSlots requires countOffset$/, pt: () => "maxSlots exige countOffset" },
  { pattern: /^Memory provider needs a "(.*)" chain$/, pt: (role) => `O provider de memória precisa da chain "${role}"` },
  { pattern: /^Bone "(.*)" is not defined$/, pt: (bone) => `Osso "${bone}" não está definido em bones` },
  { pattern: /^Serial sink needs a COM port \(e\.g\. (.*)\)$/, pt: (example) => `O sink serial precisa de uma porta COM (ex.: ${example})` },
  { pattern: /^UDP sink needs host:port \(e\.g\. (.*)\)$/, pt: (example) => `O sink UDP precisa de host:porta (ex.: ${example})` },
];

/** Returns the message in the active UI language; unknown messages pass through unchanged. */
export function localizeIssueMessage(message: string): string {
  if (getLanguage() === "en") return message;
  for (const rule of RULES) {
    const match = rule.pattern.exec(message);
    if (match) return rule.pt(...match.slice(1).map((group) => group ?? ""));
  }
  return message;
}
