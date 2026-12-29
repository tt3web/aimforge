import type { Preset, VerifyReport } from "@/schemas";

export interface ValidationIssue {
  path: string;
  message: string;
}

export interface ColumnProps {
  draft: Preset;
  issues: ValidationIssue[];
  onChange: (next: Preset) => void;
}

export interface VerifyState {
  status: "idle" | "verifying" | "done" | "error";
  report: VerifyReport | null;
  error: string | null;
  at: number | null;
}

export const CommonSigs = (preset: Preset): number => preset.sigset.length;
export const CommonChains = (preset: Preset): number => preset.chains.length;

export function issuesUnder(issues: ValidationIssue[], prefix: string): ValidationIssue[] {
  return issues.filter((issue) => issue.path === prefix || issue.path.startsWith(`${prefix}.`));
}

export function issueFor(issues: ValidationIssue[], path: string): string | undefined {
  return issues.find((issue) => issue.path === path)?.message;
}

export function countIssues(issues: ValidationIssue[], prefix: string): number {
  return issuesUnder(issues, prefix).length;
}
