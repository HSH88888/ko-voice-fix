package com.hsh.kovoicefix

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import java.io.File

class MainActivity : ComponentActivity() {

    /** 배운 짝은 앱 데이터 폴더에 남는다 (앱을 껐다 켜도 유지) */
    private val learnPath: String by lazy { File(filesDir, "learn.tsv").absolutePath }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (Engine.available) {
            Engine.loadLearning(learnPath)
        }
        setContent {
            KvfTheme {
                KvfApp(learnPath = learnPath)
            }
        }
    }

    override fun onStop() {
        super.onStop()
        if (Engine.available) Engine.saveLearning(learnPath)
    }
}
