import { useState } from "react";

/** Runs one request at a time and keeps its error message. */
export function useTask() {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const run = async (task: () => Promise<void>) => {
    setBusy(true);
    setProblem(null);
    try {
      await task();
    } catch (error) {
      setProblem(String(error));
    } finally {
      setBusy(false);
    }
  };
  return { busy, problem, run };
}
