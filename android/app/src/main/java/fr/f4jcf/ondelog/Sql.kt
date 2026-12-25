package fr.f4jcf.ondelog

/** Accès SQL minimal, pour faire tourner le même code sur Android et dans les tests (JDBC). */
interface Sql {
    fun exec(sql: String, vararg args: Any?)
    fun query(sql: String, vararg args: Any?): List<Array<Any?>>
    fun <T> tx(block: () -> T): T
}

fun Any?.asLong(): Long = when (this) {
    is Number -> this.toLong()
    is String -> this.toLongOrNull() ?: 0L
    else -> 0L
}

fun Any?.asDouble(): Double = when (this) {
    is Number -> this.toDouble()
    is String -> this.toDoubleOrNull() ?: 0.0
    else -> 0.0
}

fun Any?.asStr(): String = this?.toString() ?: ""
