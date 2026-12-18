package com.hutch.pushproof.push

import app.tauri.annotation.InvokeArg

@InvokeArg
class UpdateSurfacesArgs {
    var approvalCount: Int? = null
    var approvalId: String? = null
    var runId: String? = null
    var runStatus: String? = null
    var costKnown: Boolean? = null
    var costUsd: Double? = null
    var spentTodayKnown: Boolean? = null
    var spentTodayUsd: Double? = null
}

@InvokeArg
class ResolveSurfaceArgs {
    var kind: String? = null
    var reference: String? = null
    var candidates: String? = null
}
