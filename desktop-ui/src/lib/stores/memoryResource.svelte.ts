import { app } from "./app.svelte";
import { memoryWrites } from "./memoryWrites";
import { resources } from "./resourceStore";

const writes = memoryWrites(resources);

app.routeCmds((command, args) => writes.route(command, args));
