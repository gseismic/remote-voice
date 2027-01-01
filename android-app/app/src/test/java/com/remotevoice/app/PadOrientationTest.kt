package com.remotevoice.app

import android.content.pm.ActivityInfo
import org.junit.Assert.assertEquals
import org.junit.Test

class PadOrientationTest {
    @Test fun legacyPreferencesKeepTheirRotationModes() {
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, PadDirection.fromCode(0).request)
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, PadDirection.fromCode(1).request)
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT, PadDirection.fromCode(2).request)
        for (direction in PadDirection.entries) {
            assertEquals(direction, PadDirection.fromCode(direction.code))
        }
    }

    @Test fun unknownPreferenceFollowsTheSystem() {
        assertEquals(PadDirection.SYSTEM, PadDirection.fromCode(-1))
        assertEquals(PadDirection.SYSTEM, PadDirection.fromCode(3))
    }
}
