import { beforeEach, expect, test } from "bun:test";
import { useFilesPaneIntent } from "./files-pane-intent";

const intent = useFilesPaneIntent;

beforeEach(() => {
	intent.setState({ workspaceId: null, openChat: false });
});

test("a project row asks for the Files tab only", () => {
	intent.getState().request("ws-1");
	expect(intent.getState().consume("ws-2")).toBeNull();
	expect(intent.getState().consume("ws-1")).toEqual({ openChat: false });
	expect(intent.getState().consume("ws-1")).toBeNull();
});

test("a new workspace asks for the Files tab and a chat beside it", () => {
	intent.getState().request("ws-1", { openChat: true });
	expect(intent.getState().consume("ws-1")).toEqual({ openChat: true });
});

test("a workspace the server gave another id keeps the request", () => {
	intent.getState().request("optimistic", { openChat: true });
	intent.getState().retarget("optimistic", "canonical");
	expect(intent.getState().consume("optimistic")).toBeNull();
	expect(intent.getState().consume("canonical")).toEqual({ openChat: true });
});

test("retargeting leaves a request for another workspace alone", () => {
	intent.getState().request("ws-1");
	intent.getState().retarget("optimistic", "canonical");
	expect(intent.getState().workspaceId).toBe("ws-1");
});
