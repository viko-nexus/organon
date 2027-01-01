#!/usr/bin/env bun
import { join } from "node:path";
import { runRustCli } from "./cargo";

runRustCli(["plugins", "validate", join(import.meta.dirname, "..")]);
