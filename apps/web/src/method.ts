import { aboutOther, tally, type Other, type Target } from "./words.ts";

const $ = (id: string) => document.getElementById(id)!;
const make = (tag: string, text = "", className = "") => Object.assign(document.createElement(tag), { textContent: text, className });

fetch("./data/targets.json")
  .then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
  .then(({ targets, others }: { targets: Target[]; others: Other[] }) => {
    $("tally").textContent = tally(targets).replace(/^.*（(.*)）$/, "$1。沒達到的排在最前面。");
    $("targets").replaceChildren(
      ...targets.map((t) => {
        const row = make("tr");
        const what = make("td");
        what.append(make("b", t.metric), t.what, make("span", t.why, "why"));
        const result = make("td", "", "result");
        result.append(make("b", t.label), t.result);
        row.append(what, make("td", t.aim), result);
        return row;
      }),
    );
    $("others").replaceChildren(
      ...others.map((o) => {
        const [title, text] = aboutOther(o);
        const li = make("li");
        li.append(make("b", `${title}：`), text);
        return li;
      }),
    );
  })
  .catch((e: Error) => ($("tally").textContent = `檢驗結果載入失敗：${e.message}`));
