import { DatabaseSync } from "node:sqlite";
const path = process.argv[2];
const db = new DatabaseSync(path, { readOnly: true });
const tables = db.prepare("select name from sqlite_master where type='table'").all();
console.log("tables:", tables.map((t) => t.name).join(", "));
for (const t of tables) {
  try {
    const rows = db.prepare(`select * from ${t.name}`).all();
    console.log(`\n== ${t.name} (${rows.length})`);
    for (const r of rows.slice(0, 20)) console.log(JSON.stringify(r).slice(0, 600));
  } catch (e) {
    console.log(`== ${t.name} err: ${e.message}`);
  }
}
