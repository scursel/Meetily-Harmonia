/**
 * Beta Features Type System
 *
 * This file defines the scalable architecture for managing beta features.
 *
 * ## Adding a New Beta Feature
 * 1. Add property to BetaFeatures interface
 * 2. Add default value in DEFAULT_BETA_FEATURES
 * 3. Add analytics mapping in BETA_FEATURE_ANALYTICS_MAP
 * 4. Add UI strings in BETA_FEATURE_NAMES and BETA_FEATURE_DESCRIPTIONS
 * 5. Use in components: `betaFeatures.yourFeatureName`
 *
 * ## Graduating a Feature to Stable
 * 1. Remove property from BetaFeatures interface
 * 2. TypeScript will error at all usage sites
 * 3. Remove conditional checks - feature is now always-on
 */

export interface BetaFeatures {
  /**
   * Import audio files and retranscribe existing meetings with different language settings
   * @since v0.3.0
   */
  importAndRetranscribe: boolean;
}

export const DEFAULT_BETA_FEATURES: BetaFeatures = {
  importAndRetranscribe: false,
};

/**
 * Feature Flags Type System
 * 
 * These are general-purpose features that control UI elements and functionality.
 * Different from BetaFeatures which are for experimental releases.
 * 
 * ## Adding a New Feature Flag
 * 1. Add property to FeatureFlags interface
 * 2. Add default value in DEFAULT_FEATURE_FLAGS
 * 3. Load/Save in ConfigContext using loadFeatureFlags() / saveFeatureFlags()
 * 4. Use in components: featureFlags.yourFlagName
 * 
 * ## Toggling a Feature Flag
 * Call setFeatureFlag('flagName', true/false) from useConfig
 */

export interface FeatureFlags {
  /**
   * Show speaker names in transcript output
   * Defaults to TRUE - users expect to see who spoke
   */
  speakerNames: boolean;
  
  /**
   * Enable Markdown export of transcripts
   * Defaults to TRUE - Markdown is widely used for documentation
   */
  markdownExport: boolean;
}

export const DEFAULT_FEATURE_FLAGS: FeatureFlags = {
  speakerNames: true,
  markdownExport: true,
};

/**
 * Human-readable flag names for UI display
 */
export const FEATURE_FLAG_NAMES: Record<keyof FeatureFlags, string> = {
  speakerNames: 'Nomes dos falantes',
  markdownExport: 'Exportar Markdown',
};

/**
 * Feature flag descriptions for UI tooltips/help text
 */
export const FEATURE_FLAG_DESCRIPTIONS: Record<keyof FeatureFlags, string> = {
  speakerNames: 'Exibir nomes de falantes nas transcrições em vez de "Speaker 0", "Speaker 1", etc.',
  markdownExport: 'Permitir exportar transcrições no formato Markdown (.md)',
};

/**
 * Type-safe feature key union
 * This ensures only valid feature keys can be used
 */
export type FeatureFlagKey = keyof FeatureFlags;

/**
 * Load feature flags from localStorage
 * 
 * @returns FeatureFlags object with values from localStorage or defaults
 */
export function loadFeatureFlags(): FeatureFlags {
  if (typeof window === 'undefined') {
    return { ...DEFAULT_FEATURE_FLAGS };
  }

  try {
    const saved = localStorage.getItem('meetilyFeatureFlags');
    if (saved) {
      const parsed = JSON.parse(saved) as Partial<FeatureFlags>;
      // Merge with defaults to handle missing keys (graceful degradation)
      return { ...DEFAULT_FEATURE_FLAGS, ...parsed };
    }
  } catch (error) {
    console.error('[FeatureFlags] Failed to load from localStorage:', error);
  }

  return { ...DEFAULT_FEATURE_FLAGS };
}

/**
 * Save feature flags to localStorage
 * 
 * @param flags - FeatureFlags object to save
 */
export function saveFeatureFlags(flags: FeatureFlags): void {
  if (typeof window === 'undefined') return;

  try {
    localStorage.setItem('meetilyFeatureFlags', JSON.stringify(flags));
  } catch (error) {
    console.error('[FeatureFlags] Failed to save to localStorage:', error);
  }
}


/**
 * Human-readable feature names for UI display
 */
export const BETA_FEATURE_NAMES: Record<keyof BetaFeatures, string> = {
  importAndRetranscribe: 'Importar Áudio e Retranscrever',
};

/**
 * Feature descriptions for UI tooltips/help text
 */
export const BETA_FEATURE_DESCRIPTIONS: Record<keyof BetaFeatures, string> = {
  importAndRetranscribe: 'Importe arquivos de áudio para transcrever ou retranscrever reuniões existentes com outras configurações de idioma.',
};

/**
 * Type-safe feature key union
 * This ensures only valid feature keys can be used
 */
export type BetaFeatureKey = keyof BetaFeatures;

/**
 * Load beta features from localStorage
 *
 * @returns BetaFeatures object with values from localStorage or defaults
 */
export function loadBetaFeatures(): BetaFeatures {
  if (typeof window === 'undefined') {
    return { ...DEFAULT_BETA_FEATURES };
  }

  try {
    const saved = localStorage.getItem('betaFeatures');
    if (saved) {
      const parsed = JSON.parse(saved) as Partial<BetaFeatures>;
      // Merge with defaults to handle missing keys (graceful degradation)
      return { ...DEFAULT_BETA_FEATURES, ...parsed };
    }
  } catch (error) {
    console.error('[BetaFeatures] Failed to load from localStorage:', error);
  }

  return { ...DEFAULT_BETA_FEATURES };
}

/**
 * Save beta features to localStorage
 *
 * @param features - BetaFeatures object to save
 */
export function saveBetaFeatures(features: BetaFeatures): void {
  if (typeof window === 'undefined') return;

  try {
    localStorage.setItem('betaFeatures', JSON.stringify(features));
  } catch (error) {
    console.error('[BetaFeatures] Failed to save to localStorage:', error);
  }
}
