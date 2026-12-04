"use client"

import { Switch } from "./ui/switch"
import { Sparkles } from "lucide-react"
import { useConfig } from "@/contexts/ConfigContext"
import {
  FeatureFlagKey,
  FEATURE_FLAG_NAMES,
  FEATURE_FLAG_DESCRIPTIONS,
} from "@/types/betaFeatures"

/**
 * Stable feature toggles (not beta). Persisted by ConfigContext under
 * `meetilyFeatureFlags`; transcript components read `featureFlags` to decide
 * whether speaker-name editing and Markdown export are available.
 */
const FEATURE_ORDER: FeatureFlagKey[] = ['speakerNames', 'markdownExport'];

export function FeatureFlagSettings() {
  const { featureFlags, setFeatureFlag } = useConfig();

  return (
    <div className="bg-white rounded-lg border border-gray-200 p-6 shadow-sm">
      <div className="mb-4">
        <h3 className="text-lg font-semibold text-gray-900 flex items-center gap-2">
          <Sparkles className="h-5 w-5 text-gray-600" />
          Transcrição
        </h3>
        <p className="text-sm text-gray-600 mt-1">
          Recursos aplicados às transcrições desta e das próximas reuniões.
        </p>
      </div>

      <div className="space-y-4">
        {FEATURE_ORDER.map((featureKey) => (
          <div
            key={featureKey}
            className="flex items-center justify-between gap-6 p-4 rounded-lg bg-gray-50"
          >
            <div className="flex-1">
              <label
                htmlFor={`feature-flag-${featureKey}`}
                className="block text-sm font-medium text-gray-900"
              >
                {FEATURE_FLAG_NAMES[featureKey]}
              </label>
              <p className="text-sm text-gray-600 mt-1">
                {FEATURE_FLAG_DESCRIPTIONS[featureKey]}
              </p>
            </div>
            <Switch
              id={`feature-flag-${featureKey}`}
              checked={featureFlags[featureKey]}
              onCheckedChange={(checked) => setFeatureFlag(featureKey, checked)}
            />
          </div>
        ))}
      </div>
    </div>
  )
}