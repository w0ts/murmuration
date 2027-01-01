"use strict";
// The public page and the private one. What is in them the goggles decide: here they are only asked again, and shown as they come.
const isIn = "in" in document.querySelector("main").dataset, AGAIN = 5000;
/** As it came, before the buttons were added. */
let shown = document.getElementById("cards").innerHTML;

/** Another picture was opened or closed, or there is another link: without a new page, for a copy button may be under the finger. */
async function renew() {
  if (document.hidden) return;
  // without a login none is sent, so the browser never asks for one here
  const answer = await fetch(location.pathname, { cache: "no-store", credentials: isIn ? "same-origin" : "omit" }).catch(() => null);
  if (!answer) return;
  const now = new DOMParser().parseFromString(await answer.text(), "text/html");
  // logged out in another window
  if (isIn && !("in" in (now.querySelector("main")?.dataset ?? {}))) return location.replace("/");
  const cards = now.getElementById("cards") ?? now.querySelector("main"), text = cards?.innerHTML;
  if (!text || text === shown) return;
  shown = text;
  const main = document.querySelector("main"), fresh = document.importNode(cards, true);
  dress(fresh);
  main.replaceChildren(fresh);
}

dress(document);
setInterval(renew, AGAIN);
document.addEventListener("visibilitychange", renew);
addEventListener("pageshow", (e) => e.persisted && renew());
