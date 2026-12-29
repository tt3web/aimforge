import { useEffect, useMemo, useRef, useState, type ChangeEvent, type FormEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChevronDown, Loader2, Plus, RefreshCw, Search, Upload } from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Field, Input } from "@/ui/input";
import { Segmented } from "@/ui/controls";
import { Dialog, DialogBody, DialogContent, DialogFooter } from "@/ui/overlays";
import { migratePreset, validatePreset, type ProcessOption, type Provider } from "@/schemas";
import { api } from "@/lib/ipc";
import { useAddGame, useCatalog, useImportPreset, usePresets } from "@/lib/queries";
import { resolveAutoBuild, titleFromExecutable, validateAddGame } from "@/lib/catalog-draft";
import { cn, matchesQuery } from "@/lib/utils";
import { useAppStore } from "@/stores/app";
import { t } from "@/i18n";

type FieldKey = "name" | "process" | "module" | "build";

const PROVIDER_HINT_KEYS: Record<Provider, string> = {
  mem: "addgame.providerHintMem",
  cv: "addgame.providerHintCv",
  hybrid: "addgame.providerHintHybrid",
};

const BUILD_HINT_KEYS: Record<"catalog" | "preset" | "default", string> = {
  catalog: "addgame.buildHintCatalog",
  preset: "addgame.buildHintPreset",
  default: "addgame.buildHintDefault",
};

function describeError(error: unknown): string {
  if (error && typeof error === "object" && "issues" in error) {
    const issues = (error as { issues?: Array<{ path?: PropertyKey[]; message?: string }> }).issues;
    if (Array.isArray(issues) && issues.length > 0) {
      const first = issues[0];
      return `${first?.path?.map(String).join(".") || "preset"}: ${first?.message ?? "invalid value"}`;
    }
  }
  return error instanceof Error ? error.message : String(error);
}

/**
 * The validation messages in `catalog-draft.ts` mirror the Rust core word for word
 * (English). The dialog shows them through `t()` so a pt-BR user reads pt-BR, while
 * the raw strings stay canonical for tests and backend parity.
 */
function localizeValidation(field: FieldKey, message: string): string {
  if (field === "name") {
    if (message === "Game name is required") return t("addgame.errorNameRequired");
    if (message === "Game name must be at most 64 characters") return t("addgame.errorNameTooLong");
  } else if (field === "process") {
    if (message === "Executable is required") return t("addgame.errorProcessRequired");
    if (message === "Executable must be at most 80 characters") return t("addgame.errorProcessTooLong");
    const duplicate = /^A catalog entry already uses the executable '(.*)'$/.exec(message);
    if (duplicate) return t("addgame.errorProcessDuplicate", { process: duplicate[1] ?? "" });
  } else if (field === "module") {
    if (message === "Module is required") return t("addgame.errorModuleRequired");
    if (message === "Module must be at most 80 characters") return t("addgame.errorModuleTooLong");
  } else if (field === "build") {
    if (message === "Build must be at most 32 characters") return t("addgame.errorBuildTooLong");
  }
  return message;
}

/** Translates any known core validation message that reaches the dialog through a rejected RPC. */
function localizeCoreError(message: string): string {
  for (const field of ["name", "process", "module", "build"] as const) {
    const localized = localizeValidation(field, message);
    if (localized !== message) return localized;
  }
  return message;
}

/**
 * "Add game" modal. Primary action creates a catalogue entry plus a draft preset in unknown health and
 * hands off to Dev Tools with the attach picker focused. The secondary action imports a preset JSON
 * (migrated through the same schema gate the editor uses) and then follows the same hand-off.
 *
 * Running processes can be picked from a searchable list (clicking one fills the executable and loads
 * its modules); the text inputs stay editable so a game that is not running can still be registered.
 */
export function AddGameDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const catalog = useCatalog().data ?? [];
  const presets = usePresets().data ?? [];
  const addGame = useAddGame();
  const importPreset = useImportPreset();
  const focusDevTools = useAppStore((s) => s.focusDevTools);
  const fileInput = useRef<HTMLInputElement | null>(null);

  const [executable, setExecutable] = useState("");
  const [moduleName, setModuleName] = useState("");
  const [provider, setProvider] = useState<Provider>("mem");
  const [name, setName] = useState("");
  const [moduleTouched, setModuleTouched] = useState(false);
  const [nameTouched, setNameTouched] = useState(false);
  const [touched, setTouched] = useState<Record<FieldKey, boolean>>({ name: false, process: false, module: false, build: false });
  const [attempted, setAttempted] = useState(false);
  const [busy, setBusy] = useState<"create" | "import" | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [importError, setImportError] = useState<string | null>(null);
  const [processFilter, setProcessFilter] = useState("");
  const [picked, setPicked] = useState<{ pid: number; name: string } | null>(null);

  // Loaded on every open (staleTime 0) so the list reflects what is running right now.
  const processesQuery = useQuery({
    queryKey: ["processes"],
    queryFn: api.processList,
    enabled: open,
    staleTime: 0,
    retry: 0,
  });

  // Modules of the picked process; `picked` drives the key so switching rows refetches.
  const modulesQuery = useQuery({
    queryKey: ["modules", picked?.pid ?? null, picked?.name ?? null],
    queryFn: () => api.moduleList(picked?.pid ?? 0, picked?.name ?? ""),
    enabled: open && picked !== null,
    staleTime: 0,
    retry: 0,
  });

  useEffect(() => {
    if (!open) return;
    setExecutable("");
    setModuleName("");
    setProvider("mem");
    setName("");
    setModuleTouched(false);
    setNameTouched(false);
    setTouched({ name: false, process: false, module: false, build: false });
    setAttempted(false);
    setBusy(null);
    setFormError(null);
    setImportError(null);
    setProcessFilter("");
    setPicked(null);
  }, [open]);

  const modules = modulesQuery.data ?? [];

  // Default module: the one whose name equals the process name, else the first loaded module.
  useEffect(() => {
    if (!open || !picked || moduleTouched || !modulesQuery.data) return;
    const list = modulesQuery.data;
    const preferred = list.find((item) => item.name.toLowerCase() === picked.name.toLowerCase()) ?? list[0] ?? null;
    setModuleName(preferred ? preferred.name : "");
  }, [open, picked, moduleTouched, modulesQuery.data]);

  const filteredProcesses = useMemo(
    () => (processesQuery.data ?? []).filter((proc) => matchesQuery(processFilter, proc.name, proc.exe)),
    [processesQuery.data, processFilter],
  );

  const autoBuild = resolveAutoBuild(executable, catalog, presets);
  const check = validateAddGame({ name, process: executable, module: moduleName, provider, build: autoBuild.build }, catalog);

  function fieldError(field: FieldKey): string | null {
    const message = check.errors[field];
    if (!message) return null;
    // The build is derived and read-only: flag it as soon as it is invalid.
    if (field === "build") return localizeValidation(field, message);
    if (attempted || touched[field]) return localizeValidation(field, message);
    // A duplicate executable is worth flagging while typing, before any blur.
    if (field === "process" && message.startsWith("A catalog entry")) return localizeValidation(field, message);
    return null;
  }

  function markTouched(field: FieldKey) {
    setTouched((prev) => (prev[field] ? prev : { ...prev, [field]: true }));
  }

  function handleExecutableChange(value: string) {
    setExecutable(value);
    // Typing over the picked process detaches the module list: the modules belong to that process only.
    setPicked((prev) => (prev && prev.name.toLowerCase() === value.trim().toLowerCase() ? prev : null));
    if (!moduleTouched) setModuleName(value);
    if (!nameTouched) setName(titleFromExecutable(value));
    if (formError) setFormError(null);
  }

  function pickProcess(proc: ProcessOption) {
    setPicked({ pid: proc.pid, name: proc.name });
    setExecutable(proc.name);
    // The default module is applied as soon as the module list for this process arrives.
    setModuleName("");
    setModuleTouched(false);
    if (!nameTouched) setName(titleFromExecutable(proc.name));
    if (formError) setFormError(null);
  }

  function handleModuleSelect(value: string) {
    setModuleName(value);
    setModuleTouched(true);
    if (formError) setFormError(null);
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    setAttempted(true);
    setFormError(null);
    if (!check.ok) {
      const firstInvalid = (["process", "module", "name", "build"] as const).find((field) => check.errors[field]);
      // The build field is disabled/derived, so a build error points the user at the executable instead.
      const targetId = firstInvalid === "module" ? "add-game-module" : firstInvalid === "name" ? "add-game-name" : "add-game-executable";
      document.getElementById(targetId)?.focus();
      return;
    }
    setBusy("create");
    try {
      const res = await addGame.mutateAsync({ name: check.name, process: check.process, module: check.module, provider, build: check.build });
      onOpenChange(false);
      toast.success(t("addgame.addSuccess"), { description: t("addgame.addSuccessDescription", { title: res.catalog.title }) });
      focusDevTools(res.preset.process, res.preset.id);
    } catch (error) {
      setFormError(localizeCoreError(describeError(error)));
    } finally {
      setBusy(null);
    }
  }

  async function handleImportFile(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file || busy) return;
    setImportError(null);
    setFormError(null);
    setBusy("import");
    try {
      let raw: unknown;
      try {
        raw = JSON.parse(await file.text());
      } catch {
        throw new Error(t("addgame.importInvalidJson", { file: file.name }));
      }
      const preset = migratePreset(raw);
      const validation = validatePreset(preset);
      if (!validation.ok) {
        const first = validation.issues[0];
        const detail = first ? `${first.path || "preset"} — ${first.message}` : t("addgame.importSchemaMismatch");
        throw new Error(t("addgame.importInvalidPreset", { detail }));
      }
      const res = await importPreset.mutateAsync(preset);
      onOpenChange(false);
      const notes = [
        res.preset.id !== preset.id ? t("addgame.importNoteNewId") : null,
        res.catalogCreated ? t("addgame.importNoteCatalogCreated") : null,
      ]
        .filter(Boolean)
        .join(" · ");
      toast.success(t("addgame.importSuccess"), { description: notes ? `${res.preset.name} · ${notes}` : res.preset.name });
      focusDevTools(res.preset.process, res.preset.id);
    } catch (error) {
      const message = describeError(error);
      setImportError(message);
      toast.error(t("addgame.importErrorToast"), { description: message });
    } finally {
      setBusy(null);
    }
  }

  const modulePlaceholder =
    picked === null
      ? t("addgame.moduleSelectNoProcess")
      : modulesQuery.isPending
        ? t("addgame.moduleSelectLoading")
        : modulesQuery.isError
          ? t("addgame.moduleSelectError")
          : modules.length === 0
            ? t("addgame.moduleSelectEmpty")
            : t("addgame.moduleSelectPlaceholder");
  const moduleSelectDisabled = picked === null || modulesQuery.isPending || modulesQuery.isError || modules.length === 0;
  const moduleSelectValue = modules.some((item) => item.name === moduleName) ? moduleName : "";

  const processesError = processesQuery.isError
    ? t("addgame.processesError", { message: describeError(processesQuery.error) })
    : null;

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!busy) onOpenChange(next);
      }}
    >
      <DialogContent title={t("addgame.title")} description={t("addgame.description")} className="w-[min(520px,calc(100vw-32px))]">
        <form onSubmit={(event) => void handleSubmit(event)} noValidate>
          <DialogBody className="space-y-3.5">
            <Field
              label={t("addgame.processPicker")}
              hint={t("addgame.processPickerHint")}
              action={
                <Button variant="ghost" size="xs" onClick={() => void processesQuery.refetch()} loading={processesQuery.isFetching} disabled={!open}>
                  {processesQuery.isFetching ? null : <RefreshCw />}
                  {t("common.refresh")}
                </Button>
              }
            >
              <div className="space-y-1.5">
                {processesQuery.isPending ? (
                  <div
                    role="status"
                    className="flex h-[68px] items-center justify-center gap-2 rounded-lg border border-line bg-surface/60 text-[11.5px] text-muted"
                  >
                    <Loader2 className="size-3.5 animate-spin" aria-hidden />
                    {t("addgame.processesLoading")}
                  </div>
                ) : processesError && !processesQuery.data ? (
                  <div
                    role="alert"
                    className="flex items-center justify-between gap-2 rounded-lg border border-danger/25 bg-danger/[0.06] px-2.5 py-2 text-[11.5px] leading-snug text-[#fca5a5]"
                  >
                    <span className="min-w-0 flex-1">{processesError}</span>
                    <Button variant="secondary" size="xs" onClick={() => void processesQuery.refetch()}>
                      {t("common.retry")}
                    </Button>
                  </div>
                ) : (
                  <>
                    {processesError ? (
                      <div
                        role="alert"
                        className="flex items-center justify-between gap-2 rounded-lg border border-danger/25 bg-danger/[0.06] px-2.5 py-1.5 text-[11px] leading-snug text-[#fca5a5]"
                      >
                        <span className="min-w-0 flex-1">{processesError}</span>
                        <Button variant="secondary" size="xs" onClick={() => void processesQuery.refetch()}>
                          {t("common.retry")}
                        </Button>
                      </div>
                    ) : null}
                    <div className="relative">
                      <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-faint" aria-hidden />
                      <Input
                        value={processFilter}
                        onChange={(event) => setProcessFilter(event.target.value)}
                        placeholder={t("addgame.processSearchPlaceholder")}
                        aria-label={t("addgame.processSearch")}
                        spellCheck={false}
                        autoComplete="off"
                        className="pl-8"
                      />
                    </div>
                    <div
                      role="listbox"
                      aria-label={t("addgame.processPicker")}
                      className="scroll-thin max-h-[150px] overflow-y-auto rounded-lg border border-line bg-surface/60 p-1"
                    >
                      {filteredProcesses.length === 0 ? (
                        <p className="px-2 py-2 text-[11.5px] text-muted">
                          {(processesQuery.data?.length ?? 0) === 0 ? t("addgame.processesEmpty") : t("addgame.processesNoMatch")}
                        </p>
                      ) : (
                        filteredProcesses.map((proc) => {
                          const selected = picked?.pid === proc.pid && picked.name === proc.name;
                          return (
                            <button
                              key={`${proc.pid}-${proc.name}`}
                              type="button"
                              role="option"
                              aria-selected={selected}
                              title={proc.note ?? proc.exe}
                              onClick={() => pickProcess(proc)}
                              className={cn(
                                "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left transition-colors",
                                selected ? "bg-accent/15 ring-1 ring-accent/40" : "hover:bg-surface-2",
                              )}
                            >
                              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                                <span className="flex items-center gap-1.5">
                                  <span className="truncate font-mono text-[11.5px] leading-tight text-fg">{proc.name}</span>
                                  {proc.simulated ? (
                                    <Badge variant="ok" className="shrink-0 px-1 py-0 text-[9px]">
                                      {t("common.simulated")}
                                    </Badge>
                                  ) : null}
                                </span>
                                <span className="block truncate font-mono text-[10px] leading-tight text-faint">{proc.exe}</span>
                              </span>
                              <span className="shrink-0 font-mono text-[10px] text-faint">pid {proc.pid}</span>
                            </button>
                          );
                        })
                      )}
                    </div>
                  </>
                )}
              </div>
            </Field>

            <Field
              label={t("addgame.executable")}
              htmlFor="add-game-executable"
              error={fieldError("process")}
              hint={t("addgame.executableHint")}
            >
              <Input
                id="add-game-executable"
                mono
                value={executable}
                onChange={(event) => handleExecutableChange(event.target.value)}
                onBlur={() => markTouched("process")}
                placeholder="game.exe"
                maxLength={80}
                invalid={Boolean(fieldError("process"))}
                spellCheck={false}
                autoComplete="off"
                autoFocus
              />
            </Field>

            <Field label={t("addgame.module")} htmlFor="add-game-module" error={fieldError("module")} hint={t("addgame.moduleHint")}>
              <div className="space-y-1.5">
                <div className="relative">
                  <select
                    aria-label={t("addgame.moduleSelectAria")}
                    value={moduleSelectValue}
                    onChange={(event) => handleModuleSelect(event.target.value)}
                    disabled={moduleSelectDisabled || busy !== null}
                    className={cn(
                      "h-8 w-full appearance-none rounded-lg border border-line bg-surface-2 pl-2.5 pr-8 font-mono text-xs tracking-tight text-fg outline-none transition-[border-color,box-shadow] duration-150",
                      "hover:border-line-strong focus:border-accent/70 focus:ring-2 focus:ring-accent/15",
                      "disabled:cursor-not-allowed disabled:opacity-50",
                    )}
                  >
                    <option value="" disabled>
                      {modulePlaceholder}
                    </option>
                    {modules.map((mod) => (
                      <option key={`${mod.baseHex}-${mod.name}`} value={mod.name}>
                        {mod.name}
                      </option>
                    ))}
                  </select>
                  <ChevronDown className="pointer-events-none absolute right-2.5 top-1/2 size-3.5 -translate-y-1/2 text-faint" aria-hidden />
                </div>
                <Input
                  id="add-game-module"
                  mono
                  value={moduleName}
                  onChange={(event) => {
                    setModuleName(event.target.value);
                    setModuleTouched(true);
                    if (formError) setFormError(null);
                  }}
                  onBlur={() => markTouched("module")}
                  placeholder={executable.trim() || "game.exe"}
                  maxLength={80}
                  invalid={Boolean(fieldError("module"))}
                  spellCheck={false}
                  autoComplete="off"
                />
              </div>
            </Field>

            <Field label={t("addgame.provider")} hint={t(PROVIDER_HINT_KEYS[provider])}>
              <Segmented<Provider>
                layoutGroup="add-game-provider"
                aria-label={t("addgame.provider")}
                className="w-full"
                value={provider}
                onChange={setProvider}
                options={[
                  { value: "mem", label: "MEM" },
                  { value: "cv", label: "CV" },
                  { value: "hybrid", label: "HYBRID" },
                ]}
              />
            </Field>

            <Field label={t("addgame.name")} htmlFor="add-game-name" error={fieldError("name")} hint={t("addgame.nameHint")}>
              <Input
                id="add-game-name"
                value={name}
                onChange={(event) => {
                  setName(event.target.value);
                  setNameTouched(true);
                }}
                onBlur={() => markTouched("name")}
                placeholder={t("addgame.namePlaceholder")}
                maxLength={64}
                invalid={Boolean(fieldError("name"))}
                autoComplete="off"
              />
            </Field>

            <Field label={t("addgame.build")} htmlFor="add-game-build" error={fieldError("build")} hint={t(BUILD_HINT_KEYS[autoBuild.source])}>
              <Input id="add-game-build" mono value={autoBuild.build} disabled readOnly aria-label={t("addgame.build")} />
            </Field>

            {formError ? (
              <p role="alert" className="rounded-lg border border-danger/25 bg-danger/[0.06] px-2.5 py-2 text-[11.5px] leading-snug text-[#fca5a5]">
                {formError}
              </p>
            ) : null}
            {importError ? (
              <p role="alert" className="rounded-lg border border-danger/25 bg-danger/[0.06] px-2.5 py-2 text-[11.5px] leading-snug text-[#fca5a5]">
                {t("addgame.importFailed", { message: importError })}
              </p>
            ) : null}
          </DialogBody>

          <DialogFooter className="justify-between">
            <input ref={fileInput} type="file" accept=".json,application/json" className="hidden" onChange={(event) => void handleImportFile(event)} aria-hidden tabIndex={-1} />
            <Button variant="secondary" onClick={() => fileInput.current?.click()} loading={busy === "import"} disabled={busy !== null}>
              {busy === "import" ? null : <Upload className="size-3.5" />}
              {t("addgame.importButton")}
            </Button>
            <div className="flex items-center gap-2">
              <Button variant="ghost" onClick={() => onOpenChange(false)} disabled={busy !== null}>
                {t("common.cancel")}
              </Button>
              <Button type="submit" variant="default" loading={busy === "create"} disabled={busy !== null}>
                {busy === "create" ? null : <Plus className="size-3.5" />}
                {t("addgame.submit")}
              </Button>
            </div>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
