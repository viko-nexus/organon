// File generated from our OpenAPI spec by Stainless. See CONTRIBUTING.md for details.

import type { Organon } from "../client";

export abstract class APIResource {
	protected _client: Organon;

	constructor(client: Organon) {
		this._client = client;
	}
}
