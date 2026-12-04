# Plano de Implementação - Novas Funcionalidades

## Resumo das Funcionalidades Solicitadas

### 1. **Botão para Identificar Falantes com Nomes Personalizados**
- **Funcionalidade**: Botão que permite marcar os falantes como "Falante 1", "Falante 2", etc., e abrir um menu onde o usuário pode digitar os nomes reais de cada pessoa
- **Local**: TranscriptPanel (botões na área superior) + Modal de configuração de falantes
- **Complexidade**: Média
- **Dependencies**: 
  - Backend: Diarização já está implementada (speaker_1, speaker_2, etc.)
  - Frontend: Precisamos criar modal de edição de nomes

### 2. **Salvar Transcrição em MD (Markdown)**
- **Funcionalidade**: Botão para exportar a transcrição completa (incluindo sumário) em formato Markdown
- **Local**: TranscriptPanel (ao lado dos botões Copy e Language)
- **Complexidade**: Baixa/Média
- **Dependencies**: 
  - Já temos acesso aos transcripts
  - Precisamos adicionar geração de arquivo .md

### 3. **Melhorias no Menu de Configurações**

#### 3.1 Habilitar/Desabilitar Funções
- **Funções disponíveis para toggle**:
  - ✅ Indicadores de confiança (já existe)
  - 🔲 Ativar/desativar diarização de falantes
  - 🔲 Mostrar tempo de gravação
  - 🔲 Auto-scroll durante gravação
  - 🔲 Animação de streaming no texto
  - 🔲 Remover filler words (uh, um, er, etc.)

#### 3.2 Seletor de Processador/GPU
- **Funcionalidade**: Detectar automaticamente CPU, GPU0, GPU1 e mostrar seus nomes e memórias
- **Local**: SettingsModal ou novo componente ModelSettings
- **Complexidade**: Alta
- **Dependencies**:
  - Backend precisa expor API de detecção de hardware
  - Frontend precisa mostrar UI de seleção

#### 3.3 Configuração Clara do Modelo de Transcrição
- **Funcionalidade**: Mostrar claramente qual modelo está rodando para transcrição (ex: "whisper-large-v3") e permitir troca
- **Local**: Already partially exists in TranscriptSettings, precisa melhorar display
- **Complexidade**: Baixa
- **Dependencies**:
  - Já existe transcriptModelConfig no Contexto

## Análise Técnica

### Estrutura Atual do Projeto
- **Frontend**: Next.js app router (`meetily-repo/frontend/src`)
- **Backend Rust** (Tauri): `meetily-repo/frontend/src-tauri`
- **Estado Global**: 
  - `ConfigContext`: Configurações globais (modelos, dispositivos, idiomas)
  - `TranscriptContext`: Gerencia transcripts e metadados
  - `RecordingStateContext`: Estado da gravação

### Componentes Principais a Modificar

#### 1. **TranscriptPanel.tsx**
```typescript
// Adicionar:
- useState para gerenciar modal de nomes de falantes
- Botão "Edit Speakers" que abre modal
- Botão "Export MD" que gera arquivo markdown
```

#### 2. **VirtualizedTranscriptView.tsx**
```typescript
// Já suporta speaker prop
// Melhorar visualização quando tiver nomes personalizados
// Mapear: speaker_1 → "João Silva" (se configurado)
```

#### 3. **Criar Novo Componente: SpeakerNameEditor.tsx**
```typescript
// Modal com lista de falantes detectados
// Input por falante para editar nome
// Salvar config no ConfigContext ou IndexedDB
```

#### 4. **Criar Novo Componente: ExportModal.tsx**
```typescript
// Prévia do arquivo MD antes de baixar
// Checkbox para incluir/excluir sumário
// Botão Download
```

#### 5. **SettingsModal.tsx - Expandir Funcionalidades**
```typescript
// Nova seção "Features Toggle":
  - Toggle: Show Confidence Indicators (já existe)
  - Toggle: Enable Speaker Diarization
  - Toggle: Show Recording Time
  - Toggle: Auto-scroll on new speech
  - Toggle: Live text animation
  
// Nova seção "Hardware Selection":
  - Detecção automática de CPU/GPUs
  - Dropdown com opções:
    * CPU (default)
    * NVIDIA GeForce RTX 3060 (6GB)
    * NVIDIA GeForce RTX 4090 (24GB)
    
// Melhorar display do modelo de transcrição:
  - Mostrar nome completo do modelo atual
  - Highlight se modelo está sendo baixado/executando
```

### Backend (Rust/Tauri) - Alterações Necessárias

#### 1. **API Commands para Hardware Detection**
```rust
// src/api/commands.rs
pub fn get_hardware_info() -> Result<HardwareInfo> {
    // Detectar CPUs disponíveis
    // Detectar GPUs via CUDA/OpenCL
    // Retornar: { name: String, memory_mb: u32, type: CpuOrGpu }
}
```

#### 2. **Configuração Persistente para Nomes de Falantes**
```rust
// src/database/repositories/setting.rs
// Adicionar setting tipo "speaker_names" no JSON
{
  "speaker_1": "João Silva",
  "speaker_2": "Maria Santos",
  ...
}
```

#### 3. **Comando para Exportar MD**
```rust
// src/api/commands.rs
pub fn export_transcript_to_md(
  meeting_id: uuid::Uuid,
  include_summary: bool
) -> Result<PathBuf> {
  // Gerar conteúdo MD
  // Salvar temporariamente
  // Retornar caminho do arquivo
}
```

## Ordem de Implementação Sugerida

### Fase 1: Funcionalidades Básicas (Semana 1)
1. ✅ Criar SpeakerNameEditor modal component
2. ✅ Adicionar botão "Edit Speakers" no TranscriptPanel
3. ✅ Criar lógica de mapeamento speaker_1 → nome
4. ✅ Criar função exportToMD
5. ✅ Adicionar botão "Export MD" no TranscriptPanel

### Fase 2: Melhoria nas Configurações (Semana 2)
6. ✅ Expandir SettingsModal com toggles
7. ✅ Melhorar exibição do modelo de transcrição
8. ✅ Persistência das configurações

### Fase 3: Hardware Selection (Semana 3)
9. ✅ Implementar hardware detection backend
10. ✅ Criar UI de seleção de GPU/CPU
11. ✅ Integração com WhisperProvider

## Arquivos para Criar/Modificar

### Criar:
- `meetily-repo/frontend/src/components/SpeakerNameEditor.tsx`
- `meetily-repo/frontend/src/components/TranscriptExport.tsx` (modal export MD)

### Modificar:
- `meetily-repo/frontend/src/app/_components/TranscriptPanel.tsx`
- `meetily-repo/frontend/src/app/_components/SettingsModal.tsx`
- `meetily-repo/frontend/src/components/VirtualizedTranscriptView.tsx`
- `meetily-repo/frontend/src/contexts/ConfigContext.tsx`
- `meetily-repo/frontend/src-tauri/src/api/commands.rs`
- `meetily-repo/frontend/src-tauri/src/database/repositories/setting.rs`

## Dependências Externas
- Para detecção de GPU: Pode usar `nvidia-smi` via spawn ou bibliotecas CUDA/Rust
- Para gerar MD: Não há necessidade de lib externa, apenas string manipulation
- Para UI components: Já usamos shadcn/ui components

## Notas Importantes

1. **Compatibilidade Retroativa**: Manter backward compatibility com transcripts antigos sem speaker info
2. **Performance**: Virtualized view já lida bem com grandes listas
3. **UX**: Feedback visual claro quando fales têm nomes personalizados
4. **Storage**: Usar IndexedDB para persistir configurações locais
5. **I18n**: Considerar suporte português para termos técnicos

## Próximos Passos

Após aprovação deste plano, proceder com implementação fase por fase.
