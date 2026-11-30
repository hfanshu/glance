import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface TrashInfo {
  items: number;
  empty: boolean;
}

const POLL_MS = 2500;

/// macOS puts the trash at the right end of the dock, behind a divider.
export function Trash({ highlighted }: { highlighted: boolean }) {
  const [info, setInfo] = useState<TrashInfo | null>(null);

  useEffect(() => {
    let alive = true;
    const poll = async () => {
      try {
        const next = await invoke<TrashInfo>("trash_info");
        if (alive) setInfo(next);
      } catch (err) {
        console.warn("trash_info failed", err);
      }
    };
    void poll();
    const id = window.setInterval(() => void poll(), POLL_MS);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  const empty = info?.empty ?? true;

  return (
    <button
      type="button"
      className="dock-trash"
      data-full={!empty}
      data-drop={highlighted}
      title={empty ? "回收站（空）" : `回收站：${info?.items} 项`}
      onClick={() => {
        void invoke("trash_open").catch((err: unknown) => console.warn("trash_open failed", err));
      }}
    >
      <svg width="30" height="32" viewBox="0 0 30 32" aria-hidden="true">
        <path
          d="M6 10.5h18l-1.6 17.2a3 3 0 0 1-3 2.8H10.6a3 3 0 0 1-3-2.8z"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.7"
          strokeLinejoin="round"
        />
        <path
          d="M3.6 8.2h22.8M11.4 8.2V5.6a1.6 1.6 0 0 1 1.6-1.6h4a1.6 1.6 0 0 1 1.6 1.6v2.6"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.7"
          strokeLinecap="round"
        />
        <path
          d="M12.4 14v11M17.6 14v11"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
          opacity={empty ? 0.25 : 0.7}
        />
      </svg>
    </button>
  );
}
