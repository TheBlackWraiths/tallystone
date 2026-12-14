import { useStore } from "../../../lib/store";
import { AnalyticsPanel } from "../../Analytics";

export function DashboardView() {
  const board = useStore((s) => s.board!.board);
  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
      <div className="mx-auto max-w-6xl">
        <AnalyticsPanel workspaceId={null} boardId={board.id} />
      </div>
    </div>
  );
}
