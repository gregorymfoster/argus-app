// "AI is using 38% of the Mac" (Greg, 2026-11-29): one number a person can read, in place of
// "AI 118% · GPU 84%" (percent of one core beside percent of the graphics chip).

/**
 * The share of the Mac the AI is using, 0 to 100: the busier of its processor share (`cpuPct` is
 * percent of one core, so it is divided by the Mac's `cores`) and its graphics share. A local model
 * that fills the graphics chip reads as most of the Mac even when the processor is quiet.
 */
export function shareOfMac(cpuPct: number, gpuPct: number | null, cores: number): number {
  const cpu = cpuPct / Math.max(1, cores);
  return Math.round(Math.min(100, Math.max(0, cpu, gpuPct ?? 0)));
}
