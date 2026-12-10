import Papa from "papaparse";
import type { TaskInput } from "./types";

export function writeTaskCsv(tasks: readonly TaskInput[]) {
  return Papa.unparse({
    fields: ["title", "description", "priority"],
    data: tasks.map(({ title, description, priority }) => [title, description, priority]),
  }, {
    escapeFormulae: /^(?:[\t\r\n]|[\s\p{Cf}]*[=+\-@＝＋－＠])/u,
  });
}
