"use client"

import { useCallback, useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Cpu, Gauge } from "lucide-react"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "./ui/select"
import {
  CPU_DEVICE_VALUE,
  ComputeDeviceOption,
  formatComputeDeviceLabel,
  loadComputeDevice,
  setComputeDevice,
} from "@/lib/computeDevice"

/**
 * Picks the ONNX execution provider target used by the Parakeet engine:
 * CPU, or one specific DXGI adapter (DirectML device id = adapter index).
 * Persisted as `meetilyComputeDevice` and mirrored to Rust, which reloads the
 * loaded model so the change takes effect immediately.
 */
export function ComputeDeviceSettings() {
  const [options, setOptions] = useState<ComputeDeviceOption[]>([])
  const [value, setValue] = useState<string>(() => loadComputeDevice() ?? CPU_DEVICE_VALUE)
  const [activeValue, setActiveValue] = useState<string | null>(null)
  const [status, setStatus] = useState<string | null>(null)
  const [isSaving, setIsSaving] = useState(false)

  useEffect(() => {
    let cancelled = false

    const load = async () => {
      try {
        const [devices, active] = await Promise.all([
          invoke<ComputeDeviceOption[]>('get_available_compute_devices'),
          invoke<string>('get_compute_device_selection'),
        ])
        if (cancelled) return

        setOptions(devices)
        setActiveValue(active)

        const stored = loadComputeDevice()
        if (stored && devices.some((device) => device.value === stored)) {
          setValue(stored)
        } else {
          setValue(active)
        }
      } catch (error) {
        if (!cancelled) {
          setStatus(
            `Não foi possível listar os dispositivos de processamento: ${error instanceof Error ? error.message : String(error)}`
          )
        }
      }
    }

    load()
    return () => {
      cancelled = true
    }
  }, [])

  const handleChange = useCallback(async (next: string) => {
    setValue(next)
    setIsSaving(true)
    setStatus(null)
    try {
      await setComputeDevice(next)
      setActiveValue(next)
      setStatus(
        'Dispositivo aplicado. Se um modelo Parakeet já estava carregado, ele foi recarregado neste dispositivo.'
      )
    } catch (error) {
      setStatus(
        `Falha ao aplicar o dispositivo: ${error instanceof Error ? error.message : String(error)}`
      )
    } finally {
      setIsSaving(false)
    }
  }, [])

  return (
    <div className="bg-white rounded-lg border border-gray-200 p-6 shadow-sm">
      <div className="mb-4">
        <h3 className="text-lg font-semibold text-gray-900 flex items-center gap-2">
          <Gauge className="h-5 w-5 text-gray-600" />
          Dispositivo de processamento
        </h3>
        <p className="text-sm text-gray-600 mt-1">
          Onde o motor de transcrição Parakeet executa. Escolha a CPU ou uma GPU específica
          (DirectML) pelo nome do adaptador.
        </p>
      </div>

      <Select value={value} onValueChange={handleChange} disabled={isSaving}>
        <SelectTrigger className="focus:ring-1 focus:ring-blue-500 focus:border-blue-500">
          <SelectValue placeholder="Selecione o dispositivo" />
        </SelectTrigger>
        <SelectContent>
          {options.map((option) => (
            <SelectItem key={option.value} value={option.value}>
              {option.kind === 'cpu' ? `🖥️ ${option.label}` : `⚡ ${option.label}`}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>

      <div className="mt-4 space-y-2 text-sm">
        <p className="flex items-center gap-2 text-gray-700">
          <Cpu className="h-4 w-4 text-gray-500" />
          <span>
            Em uso agora:{' '}
            <span className="font-medium">
              {activeValue ? formatComputeDeviceLabel(activeValue, options) : 'carregando…'}
            </span>
          </span>
        </p>

        {status && <p className="text-gray-600">{status}</p>}

        <p className="text-xs text-gray-500">
          A variável de ambiente <code>MEETILY_DML_DEVICE</code> tem prioridade sobre esta
          escolha. <code>cpu</code> desativa o DirectML e usa o provedor de execução da CPU
          (não exige o CUDA toolkit).
        </p>
      </div>
    </div>
  )
}