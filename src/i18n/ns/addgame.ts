import type { Bundle } from "../index";

const bundle: Bundle = {
  pt: {
    title: "Adicionar jogo",
    description: "Registra um título personalizado com um preset rascunho em saúde desconhecida e abre o Dev tools focado no alvo de anexo.",

    processPicker: "Processos em execução",
    processPickerHint: "Clique em um processo para preencher executável e módulo, ou digite manualmente o nome de um jogo que não está rodando.",
    processSearch: "Buscar processos",
    processSearchPlaceholder: "Filtrar por nome ou caminho…",
    processesLoading: "Carregando processos…",
    processesError: "Não foi possível listar os processos: {message}",
    processesEmpty: "Nenhum processo em execução foi encontrado.",
    processesNoMatch: "Nenhum processo corresponde ao filtro.",

    executable: "Executável",
    executableHint: "Nome do processo exatamente como o Windows informa, ex.: KestrelClient-Win64-Shipping.exe.",

    module: "Módulo",
    moduleHint: "Módulo onde as assinaturas serão varridas.",
    moduleSelectAria: "Módulos carregados no processo",
    moduleSelectNoProcess: "Selecione um processo acima para listar os módulos",
    moduleSelectLoading: "Carregando módulos…",
    moduleSelectError: "Não foi possível carregar os módulos",
    moduleSelectEmpty: "Nenhum módulo disponível",
    moduleSelectPlaceholder: "Escolha um módulo da lista",

    provider: "Provedor",
    providerHintMem: "Somente assinaturas, cadeias de ponteiros e ReadProcessMemory.",
    providerHintCv: "Somente detector ONNX — o processo nunca é aberto.",
    providerHintHybrid: "Entidades de memória filtradas pelo detector ONNX.",

    name: "Nome",
    nameHint: "Aparece no cartão do catálogo e na lista de presets.",
    namePlaceholder: "Título do jogo",

    build: "Build (automático)",
    buildHintCatalog: "Do catálogo: build detectado para este executável.",
    buildHintPreset: "Maior build entre os presets deste processo.",
    buildHintDefault: "Sem referência para este executável; usando 1.0.0.",

    importButton: "Importar preset",
    importFailed: "Falha ao importar: {message}",
    importInvalidJson: "'{file}' não é um JSON válido.",
    importInvalidPreset: "Preset inválido: {detail}",
    importSchemaMismatch: "esquema incompatível",
    importSuccess: "Preset importado",
    importNoteNewId: "um novo id foi atribuído",
    importNoteCatalogCreated: "jogo adicionado ao catálogo · saúde desconhecida",
    importErrorToast: "Falha ao importar",

    addSuccess: "Jogo adicionado",
    addSuccessDescription: "{title} · saúde das assinaturas desconhecida até o preset ser verificado",
    submit: "Adicionar jogo",

    errorNameRequired: "O nome do jogo é obrigatório",
    errorNameTooLong: "O nome do jogo deve ter no máximo 64 caracteres",
    errorProcessRequired: "O executável é obrigatório",
    errorProcessTooLong: "O executável deve ter no máximo 80 caracteres",
    errorProcessDuplicate: "Já existe um item no catálogo com o executável '{process}'",
    errorModuleRequired: "O módulo é obrigatório",
    errorModuleTooLong: "O módulo deve ter no máximo 80 caracteres",
    errorBuildTooLong: "O build deve ter no máximo 32 caracteres",
  },
  en: {
    title: "Add game",
    description: "Registers a custom title with a draft preset in unknown health, then opens Dev tools focused on its attach target.",

    processPicker: "Running processes",
    processPickerHint: "Click a process to fill the executable and module, or type the name of a game that is not running.",
    processSearch: "Search processes",
    processSearchPlaceholder: "Filter by name or path…",
    processesLoading: "Loading processes…",
    processesError: "Could not list processes: {message}",
    processesEmpty: "No running process was found.",
    processesNoMatch: "No process matches the filter.",

    executable: "Executable",
    executableHint: "Process name exactly as Windows reports it, e.g. KestrelClient-Win64-Shipping.exe.",

    module: "Module",
    moduleHint: "Module the signatures will be scanned in.",
    moduleSelectAria: "Modules loaded in the process",
    moduleSelectNoProcess: "Select a process above to list its modules",
    moduleSelectLoading: "Loading modules…",
    moduleSelectError: "Could not load the modules",
    moduleSelectEmpty: "No modules available",
    moduleSelectPlaceholder: "Pick a module from the list",

    provider: "Provider",
    providerHintMem: "Signatures, pointer chains and ReadProcessMemory only.",
    providerHintCv: "ONNX detector only — the process is never opened.",
    providerHintHybrid: "Memory entities gated by the ONNX detector.",

    name: "Name",
    nameHint: "Shown on the catalogue card and in the preset list.",
    namePlaceholder: "Game title",

    build: "Build (automatic)",
    buildHintCatalog: "From the catalogue: build detected for this executable.",
    buildHintPreset: "Highest build among presets for this process.",
    buildHintDefault: "No reference for this executable; using 1.0.0.",

    importButton: "Import preset",
    importFailed: "Import failed: {message}",
    importInvalidJson: "'{file}' is not valid JSON.",
    importInvalidPreset: "Preset is not valid: {detail}",
    importSchemaMismatch: "schema mismatch",
    importSuccess: "Preset imported",
    importNoteNewId: "a new id was assigned",
    importNoteCatalogCreated: "game added to catalog · health unknown",
    importErrorToast: "Import failed",

    addSuccess: "Game added",
    addSuccessDescription: "{title} · signature health unknown until the preset is verified",
    submit: "Add game",

    errorNameRequired: "Game name is required",
    errorNameTooLong: "Game name must be at most 64 characters",
    errorProcessRequired: "Executable is required",
    errorProcessTooLong: "Executable must be at most 80 characters",
    errorProcessDuplicate: "A catalog entry already uses the executable '{process}'",
    errorModuleRequired: "Module is required",
    errorModuleTooLong: "Module must be at most 80 characters",
    errorBuildTooLong: "Build must be at most 32 characters",
  },
};

export default bundle;
