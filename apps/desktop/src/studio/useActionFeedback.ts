// Serialize toolbar actions so asynchronous saves and launches use one draft at a time.
import { useCallback, useRef, useState } from "react";

export function useActionFeedback() {
  const pending = useRef(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");

  const perform = useCallback(async (task: () => Promise<void>) => {
    if (pending.current) return;
    pending.current = true;
    setBusy(true);
    setNotice("");
    setError("");
    try {
      await task();
    } catch (error) {
      setError(String(error));
    } finally {
      pending.current = false;
      setBusy(false);
    }
  }, []);

  return { busy, notice, error, setNotice, setError, perform };
}

export type ActionFeedback = ReturnType<typeof useActionFeedback>;
