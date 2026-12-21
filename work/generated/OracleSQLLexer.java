// Generated from OracleSQL.g4 by ANTLR 4.9.2
import org.antlr.v4.runtime.Lexer;
import org.antlr.v4.runtime.CharStream;
import org.antlr.v4.runtime.Token;
import org.antlr.v4.runtime.TokenStream;
import org.antlr.v4.runtime.*;
import org.antlr.v4.runtime.atn.*;
import org.antlr.v4.runtime.dfa.DFA;
import org.antlr.v4.runtime.misc.*;

@SuppressWarnings({"all", "warnings", "unchecked", "unused", "cast"})
public class OracleSQLLexer extends Lexer {
	static { RuntimeMetaData.checkVersion("4.9.2", RuntimeMetaData.VERSION); }

	protected static final DFA[] _decisionToDFA;
	protected static final PredictionContextCache _sharedContextCache =
		new PredictionContextCache();
	public static final int
		STR=1, DIGITS=2, FLOAT_VAL=3, NUMBER=4, HEX_NUM=5, PLUS=6, MINUS=7, STAR=8, 
		SLASH=9, CONCAT=10, EQ=11, OR=12, NEQ=13, LT=14, GT=15, LTE=16, GTE=17, 
		LPAR=18, RPAR=19, COMMA=20, DOT=21, SEMICOLON=22, COLON=23, QUESTION=24, 
		SELECT=25, FROM=26, WHERE=27, CREATE=28, TABLE=29, INDEX=30, VIEW=31, 
		DATABASE=32, SCHEMA=33, USER=34, TO=35, DROP=36, ALTER=37, ADD=38, COLUMN=39, 
		DEFAULT=40, UNIQUE=41, PRIMARY=42, KEY=43, FOREIGN=44, REFERENCES=45, 
		CHECK=46, NUMERIC=47, DECIMAL=48, INT=49, INTEGER=50, FLOAT=51, REAL=52, 
		DOUBLE=53, VARCHAR=54, VARCHAR2=55, CHAR=56, TEXT=57, STRING=58, DATE=59, 
		TIMESTAMP=60, TIME=61, BOOLEAN=62, COUNT=63, SUM=64, AVG=65, MIN=66, MAX=67, 
		OVER=68, PARTITION=69, ROW_NUMBER=70, ROWNUM=71, SYSDATE=72, SYSTIMESTAMP=73, 
		DECODE=74, NVL=75, TO_CHAR=76, TO_DATE=77, CURRENT_DATE=78, CURRENT_TIMESTAMP=79, 
		SUBSTR=80, LENGTH=81, UPPER=82, LOWER=83, ROUND=84, FLOOR=85, CEIL=86, 
		ABS=87, NULLIF=88, COALESCE=89, TRUNCATE=90, RENAME=91, REPLACE=92, GRANT=93, 
		REVOKE=94, COMMENT=95, TRANSACTION=96, COMMIT=97, ROLLBACK=98, IF=99, 
		EXISTS=100, MATERIALIZED=101, IF_NOT_EXISTS=102, IF_EXISTS=103, IF_DEFERRED=104, 
		FIRST=105, FETCH=106, ROWS=107, ONLY=108, TRUE=109, FALSE=110, NULL=111, 
		ASC=112, DESC=113, LIMIT=114, ORDER=115, ID=116, AND=117, AS=118, BY=119, 
		IF_INVALID=120, EOF_TOKEN=121;
	public static String[] channelNames = {
		"DEFAULT_TOKEN_CHANNEL", "HIDDEN"
	};

	public static String[] modeNames = {
		"DEFAULT_MODE"
	};

	private static String[] makeRuleNames() {
		return new String[] {
			"STR", "DIGITS", "FLOAT_VAL", "NUMBER", "HEX_NUM", "PLUS", "MINUS", "STAR", 
			"SLASH", "CONCAT", "EQ", "OR", "NEQ", "LT", "GT", "LTE", "GTE", "LPAR", 
			"RPAR", "COMMA", "DOT", "SEMICOLON", "COLON", "QUESTION", "SELECT", "FROM", 
			"WHERE", "CREATE", "TABLE", "INDEX", "VIEW", "DATABASE", "SCHEMA", "USER", 
			"TO", "DROP", "ALTER", "ADD", "COLUMN", "DEFAULT", "UNIQUE", "PRIMARY", 
			"KEY", "FOREIGN", "REFERENCES", "CHECK", "NUMERIC", "DECIMAL", "INT", 
			"INTEGER", "FLOAT", "REAL", "DOUBLE", "VARCHAR", "VARCHAR2", "CHAR", 
			"TEXT", "STRING", "DATE", "TIMESTAMP", "TIME", "BOOLEAN", "COUNT", "SUM", 
			"AVG", "MIN", "MAX", "OVER", "PARTITION", "ROW_NUMBER", "ROWNUM", "SYSDATE", 
			"SYSTIMESTAMP", "DECODE", "NVL", "TO_CHAR", "TO_DATE", "CURRENT_DATE", 
			"CURRENT_TIMESTAMP", "SUBSTR", "LENGTH", "UPPER", "LOWER", "ROUND", "FLOOR", 
			"CEIL", "ABS", "NULLIF", "COALESCE", "TRUNCATE", "RENAME", "REPLACE", 
			"GRANT", "REVOKE", "COMMENT", "TRANSACTION", "COMMIT", "ROLLBACK", "IF", 
			"EXISTS", "MATERIALIZED", "IF_NOT_EXISTS", "IF_EXISTS", "IF_DEFERRED", 
			"FIRST", "FETCH", "ROWS", "ONLY", "TRUE", "FALSE", "NULL", "ASC", "DESC", 
			"LIMIT", "ORDER", "ID", "AND", "AS", "BY", "IF_INVALID", "EOF_TOKEN"
		};
	}
	public static final String[] ruleNames = makeRuleNames();

	private static String[] makeLiteralNames() {
		return new String[] {
			null, null, null, null, null, null, "'+'", "'-'", "'*'", "'/'", "'||'", 
			"'='", "'OR'", null, "'<'", "'>'", "'<='", "'>='", "'('", "')'", "','", 
			"'.'", "';'", "':'", "'?'", "'SELECT'", "'FROM'", "'WHERE'", "'CREATE'", 
			"'TABLE'", "'INDEX'", "'VIEW'", "'DATABASE'", "'SCHEMA'", "'USER'", "'TO'", 
			"'DROP'", "'ALTER'", "'ADD'", "'COLUMN'", "'DEFAULT'", "'UNIQUE'", "'PRIMARY'", 
			"'KEY'", "'FOREIGN'", "'REFERENCES'", "'CHECK'", "'NUMERIC'", "'DECIMAL'", 
			"'INT'", "'INTEGER'", "'FLOAT'", "'REAL'", "'DOUBLE'", "'VARCHAR'", "'VARCHAR2'", 
			"'CHAR'", "'TEXT'", "'STRING'", "'DATE'", "'TIMESTAMP'", "'TIME'", "'BOOLEAN'", 
			"'COUNT'", "'SUM'", "'AVG'", "'MIN'", "'MAX'", "'OVER'", "'PARTITION'", 
			"'ROW_NUMBER'", "'ROWNUM'", "'SYSDATE'", "'SYSTIMESTAMP'", "'DECODE'", 
			"'NVL'", "'TO_CHAR'", "'TO_DATE'", "'CURRENT_DATE'", "'CURRENT_TIMESTAMP'", 
			"'SUBSTR'", "'LENGTH'", "'UPPER'", "'LOWER'", "'ROUND'", "'FLOOR'", "'CEIL'", 
			"'ABS'", "'NULLIF'", "'COALESCE'", "'TRUNCATE'", "'RENAME'", "'REPLACE'", 
			"'GRANT'", "'REVOKE'", "'COMMENT'", "'TRANSACTION'", "'COMMIT'", "'ROLLBACK'", 
			"'IF'", "'EXISTS'", "'MATERIALIZED'", null, null, null, "'FIRST'", "'FETCH'", 
			"'ROWS'", "'ONLY'", "'TRUE'", "'FALSE'", "'NULL'", "'ASC'", "'DESC'", 
			"'LIMIT'", "'ORDER'", null, "'AND'", "'AS'", "'BY'", null, "'__EOF__'"
		};
	}
	private static final String[] _LITERAL_NAMES = makeLiteralNames();
	private static String[] makeSymbolicNames() {
		return new String[] {
			null, "STR", "DIGITS", "FLOAT_VAL", "NUMBER", "HEX_NUM", "PLUS", "MINUS", 
			"STAR", "SLASH", "CONCAT", "EQ", "OR", "NEQ", "LT", "GT", "LTE", "GTE", 
			"LPAR", "RPAR", "COMMA", "DOT", "SEMICOLON", "COLON", "QUESTION", "SELECT", 
			"FROM", "WHERE", "CREATE", "TABLE", "INDEX", "VIEW", "DATABASE", "SCHEMA", 
			"USER", "TO", "DROP", "ALTER", "ADD", "COLUMN", "DEFAULT", "UNIQUE", 
			"PRIMARY", "KEY", "FOREIGN", "REFERENCES", "CHECK", "NUMERIC", "DECIMAL", 
			"INT", "INTEGER", "FLOAT", "REAL", "DOUBLE", "VARCHAR", "VARCHAR2", "CHAR", 
			"TEXT", "STRING", "DATE", "TIMESTAMP", "TIME", "BOOLEAN", "COUNT", "SUM", 
			"AVG", "MIN", "MAX", "OVER", "PARTITION", "ROW_NUMBER", "ROWNUM", "SYSDATE", 
			"SYSTIMESTAMP", "DECODE", "NVL", "TO_CHAR", "TO_DATE", "CURRENT_DATE", 
			"CURRENT_TIMESTAMP", "SUBSTR", "LENGTH", "UPPER", "LOWER", "ROUND", "FLOOR", 
			"CEIL", "ABS", "NULLIF", "COALESCE", "TRUNCATE", "RENAME", "REPLACE", 
			"GRANT", "REVOKE", "COMMENT", "TRANSACTION", "COMMIT", "ROLLBACK", "IF", 
			"EXISTS", "MATERIALIZED", "IF_NOT_EXISTS", "IF_EXISTS", "IF_DEFERRED", 
			"FIRST", "FETCH", "ROWS", "ONLY", "TRUE", "FALSE", "NULL", "ASC", "DESC", 
			"LIMIT", "ORDER", "ID", "AND", "AS", "BY", "IF_INVALID", "EOF_TOKEN"
		};
	}
	private static final String[] _SYMBOLIC_NAMES = makeSymbolicNames();
	public static final Vocabulary VOCABULARY = new VocabularyImpl(_LITERAL_NAMES, _SYMBOLIC_NAMES);

	/**
	 * @deprecated Use {@link #VOCABULARY} instead.
	 */
	@Deprecated
	public static final String[] tokenNames;
	static {
		tokenNames = new String[_SYMBOLIC_NAMES.length];
		for (int i = 0; i < tokenNames.length; i++) {
			tokenNames[i] = VOCABULARY.getLiteralName(i);
			if (tokenNames[i] == null) {
				tokenNames[i] = VOCABULARY.getSymbolicName(i);
			}

			if (tokenNames[i] == null) {
				tokenNames[i] = "<INVALID>";
			}
		}
	}

	@Override
	@Deprecated
	public String[] getTokenNames() {
		return tokenNames;
	}

	@Override

	public Vocabulary getVocabulary() {
		return VOCABULARY;
	}


	public OracleSQLLexer(CharStream input) {
		super(input);
		_interp = new LexerATNSimulator(this,_ATN,_decisionToDFA,_sharedContextCache);
	}

	@Override
	public String getGrammarFileName() { return "OracleSQL.g4"; }

	@Override
	public String[] getRuleNames() { return ruleNames; }

	@Override
	public String getSerializedATN() { return _serializedATN; }

	@Override
	public String[] getChannelNames() { return channelNames; }

	@Override
	public String[] getModeNames() { return modeNames; }

	@Override
	public ATN getATN() { return _ATN; }

	public static final String _serializedATN =
		"\3\u608b\ua72a\u8133\ub9ed\u417c\u3be7\u7786\u5964\2{\u03f2\b\1\4\2\t"+
		"\2\4\3\t\3\4\4\t\4\4\5\t\5\4\6\t\6\4\7\t\7\4\b\t\b\4\t\t\t\4\n\t\n\4\13"+
		"\t\13\4\f\t\f\4\r\t\r\4\16\t\16\4\17\t\17\4\20\t\20\4\21\t\21\4\22\t\22"+
		"\4\23\t\23\4\24\t\24\4\25\t\25\4\26\t\26\4\27\t\27\4\30\t\30\4\31\t\31"+
		"\4\32\t\32\4\33\t\33\4\34\t\34\4\35\t\35\4\36\t\36\4\37\t\37\4 \t \4!"+
		"\t!\4\"\t\"\4#\t#\4$\t$\4%\t%\4&\t&\4\'\t\'\4(\t(\4)\t)\4*\t*\4+\t+\4"+
		",\t,\4-\t-\4.\t.\4/\t/\4\60\t\60\4\61\t\61\4\62\t\62\4\63\t\63\4\64\t"+
		"\64\4\65\t\65\4\66\t\66\4\67\t\67\48\t8\49\t9\4:\t:\4;\t;\4<\t<\4=\t="+
		"\4>\t>\4?\t?\4@\t@\4A\tA\4B\tB\4C\tC\4D\tD\4E\tE\4F\tF\4G\tG\4H\tH\4I"+
		"\tI\4J\tJ\4K\tK\4L\tL\4M\tM\4N\tN\4O\tO\4P\tP\4Q\tQ\4R\tR\4S\tS\4T\tT"+
		"\4U\tU\4V\tV\4W\tW\4X\tX\4Y\tY\4Z\tZ\4[\t[\4\\\t\\\4]\t]\4^\t^\4_\t_\4"+
		"`\t`\4a\ta\4b\tb\4c\tc\4d\td\4e\te\4f\tf\4g\tg\4h\th\4i\ti\4j\tj\4k\t"+
		"k\4l\tl\4m\tm\4n\tn\4o\to\4p\tp\4q\tq\4r\tr\4s\ts\4t\tt\4u\tu\4v\tv\4"+
		"w\tw\4x\tx\4y\ty\4z\tz\3\2\3\2\3\2\3\2\7\2\u00fa\n\2\f\2\16\2\u00fd\13"+
		"\2\3\2\3\2\3\3\6\3\u0102\n\3\r\3\16\3\u0103\3\4\6\4\u0107\n\4\r\4\16\4"+
		"\u0108\3\4\3\4\6\4\u010d\n\4\r\4\16\4\u010e\5\4\u0111\n\4\3\5\6\5\u0114"+
		"\n\5\r\5\16\5\u0115\3\6\3\6\3\6\3\6\6\6\u011c\n\6\r\6\16\6\u011d\3\7\3"+
		"\7\3\b\3\b\3\t\3\t\3\n\3\n\3\13\3\13\3\13\3\f\3\f\3\r\3\r\3\r\3\16\3\16"+
		"\3\16\3\16\5\16\u0134\n\16\3\17\3\17\3\20\3\20\3\21\3\21\3\21\3\22\3\22"+
		"\3\22\3\23\3\23\3\24\3\24\3\25\3\25\3\26\3\26\3\27\3\27\3\30\3\30\3\31"+
		"\3\31\3\32\3\32\3\32\3\32\3\32\3\32\3\32\3\33\3\33\3\33\3\33\3\33\3\34"+
		"\3\34\3\34\3\34\3\34\3\34\3\35\3\35\3\35\3\35\3\35\3\35\3\35\3\36\3\36"+
		"\3\36\3\36\3\36\3\36\3\37\3\37\3\37\3\37\3\37\3\37\3 \3 \3 \3 \3 \3!\3"+
		"!\3!\3!\3!\3!\3!\3!\3!\3\"\3\"\3\"\3\"\3\"\3\"\3\"\3#\3#\3#\3#\3#\3$\3"+
		"$\3$\3%\3%\3%\3%\3%\3&\3&\3&\3&\3&\3&\3\'\3\'\3\'\3\'\3(\3(\3(\3(\3(\3"+
		"(\3(\3)\3)\3)\3)\3)\3)\3)\3)\3*\3*\3*\3*\3*\3*\3*\3+\3+\3+\3+\3+\3+\3"+
		"+\3+\3,\3,\3,\3,\3-\3-\3-\3-\3-\3-\3-\3-\3.\3.\3.\3.\3.\3.\3.\3.\3.\3"+
		".\3.\3/\3/\3/\3/\3/\3/\3\60\3\60\3\60\3\60\3\60\3\60\3\60\3\60\3\61\3"+
		"\61\3\61\3\61\3\61\3\61\3\61\3\61\3\62\3\62\3\62\3\62\3\63\3\63\3\63\3"+
		"\63\3\63\3\63\3\63\3\63\3\64\3\64\3\64\3\64\3\64\3\64\3\65\3\65\3\65\3"+
		"\65\3\65\3\66\3\66\3\66\3\66\3\66\3\66\3\66\3\67\3\67\3\67\3\67\3\67\3"+
		"\67\3\67\3\67\38\38\38\38\38\38\38\38\38\39\39\39\39\39\3:\3:\3:\3:\3"+
		":\3;\3;\3;\3;\3;\3;\3;\3<\3<\3<\3<\3<\3=\3=\3=\3=\3=\3=\3=\3=\3=\3=\3"+
		">\3>\3>\3>\3>\3?\3?\3?\3?\3?\3?\3?\3?\3@\3@\3@\3@\3@\3@\3A\3A\3A\3A\3"+
		"B\3B\3B\3B\3C\3C\3C\3C\3D\3D\3D\3D\3E\3E\3E\3E\3E\3F\3F\3F\3F\3F\3F\3"+
		"F\3F\3F\3F\3G\3G\3G\3G\3G\3G\3G\3G\3G\3G\3G\3H\3H\3H\3H\3H\3H\3H\3I\3"+
		"I\3I\3I\3I\3I\3I\3I\3J\3J\3J\3J\3J\3J\3J\3J\3J\3J\3J\3J\3J\3K\3K\3K\3"+
		"K\3K\3K\3K\3L\3L\3L\3L\3M\3M\3M\3M\3M\3M\3M\3M\3N\3N\3N\3N\3N\3N\3N\3"+
		"N\3O\3O\3O\3O\3O\3O\3O\3O\3O\3O\3O\3O\3O\3P\3P\3P\3P\3P\3P\3P\3P\3P\3"+
		"P\3P\3P\3P\3P\3P\3P\3P\3P\3Q\3Q\3Q\3Q\3Q\3Q\3Q\3R\3R\3R\3R\3R\3R\3R\3"+
		"S\3S\3S\3S\3S\3S\3T\3T\3T\3T\3T\3T\3U\3U\3U\3U\3U\3U\3V\3V\3V\3V\3V\3"+
		"V\3W\3W\3W\3W\3W\3X\3X\3X\3X\3Y\3Y\3Y\3Y\3Y\3Y\3Y\3Z\3Z\3Z\3Z\3Z\3Z\3"+
		"Z\3Z\3Z\3[\3[\3[\3[\3[\3[\3[\3[\3[\3\\\3\\\3\\\3\\\3\\\3\\\3\\\3]\3]\3"+
		"]\3]\3]\3]\3]\3]\3^\3^\3^\3^\3^\3^\3_\3_\3_\3_\3_\3_\3_\3`\3`\3`\3`\3"+
		"`\3`\3`\3`\3a\3a\3a\3a\3a\3a\3a\3a\3a\3a\3a\3a\3b\3b\3b\3b\3b\3b\3b\3"+
		"c\3c\3c\3c\3c\3c\3c\3c\3c\3d\3d\3d\3e\3e\3e\3e\3e\3e\3e\3f\3f\3f\3f\3"+
		"f\3f\3f\3f\3f\3f\3f\3f\3f\3g\3g\3g\3g\3g\3g\3g\3g\3g\3g\3g\3g\3g\3g\3"+
		"h\3h\3h\3h\3h\3h\3h\3h\3h\3h\3i\3i\3i\3i\3i\3i\3i\3i\3i\3i\3i\3i\3j\3"+
		"j\3j\3j\3j\3j\3k\3k\3k\3k\3k\3k\3l\3l\3l\3l\3l\3m\3m\3m\3m\3m\3n\3n\3"+
		"n\3n\3n\3o\3o\3o\3o\3o\3o\3p\3p\3p\3p\3p\3q\3q\3q\3q\3r\3r\3r\3r\3r\3"+
		"s\3s\3s\3s\3s\3s\3t\3t\3t\3t\3t\3t\3u\3u\7u\u03cc\nu\fu\16u\u03cf\13u"+
		"\3v\3v\3v\3v\3w\3w\3w\3x\3x\3x\3y\3y\3y\3y\3y\3y\3y\3y\3y\3y\3y\3y\3y"+
		"\3y\3y\3y\3z\3z\3z\3z\3z\3z\3z\3z\2\2{\3\3\5\4\7\5\t\6\13\7\r\b\17\t\21"+
		"\n\23\13\25\f\27\r\31\16\33\17\35\20\37\21!\22#\23%\24\'\25)\26+\27-\30"+
		"/\31\61\32\63\33\65\34\67\359\36;\37= ?!A\"C#E$G%I&K\'M(O)Q*S+U,W-Y.["+
		"/]\60_\61a\62c\63e\64g\65i\66k\67m8o9q:s;u<w=y>{?}@\177A\u0081B\u0083"+
		"C\u0085D\u0087E\u0089F\u008bG\u008dH\u008fI\u0091J\u0093K\u0095L\u0097"+
		"M\u0099N\u009bO\u009dP\u009fQ\u00a1R\u00a3S\u00a5T\u00a7U\u00a9V\u00ab"+
		"W\u00adX\u00afY\u00b1Z\u00b3[\u00b5\\\u00b7]\u00b9^\u00bb_\u00bd`\u00bf"+
		"a\u00c1b\u00c3c\u00c5d\u00c7e\u00c9f\u00cbg\u00cdh\u00cfi\u00d1j\u00d3"+
		"k\u00d5l\u00d7m\u00d9n\u00dbo\u00ddp\u00dfq\u00e1r\u00e3s\u00e5t\u00e7"+
		"u\u00e9v\u00ebw\u00edx\u00efy\u00f1z\u00f3{\3\2\7\3\2))\3\2\62;\5\2\62"+
		";CHch\5\2C\\aac|\6\2\62;C\\aac|\2\u03fb\2\3\3\2\2\2\2\5\3\2\2\2\2\7\3"+
		"\2\2\2\2\t\3\2\2\2\2\13\3\2\2\2\2\r\3\2\2\2\2\17\3\2\2\2\2\21\3\2\2\2"+
		"\2\23\3\2\2\2\2\25\3\2\2\2\2\27\3\2\2\2\2\31\3\2\2\2\2\33\3\2\2\2\2\35"+
		"\3\2\2\2\2\37\3\2\2\2\2!\3\2\2\2\2#\3\2\2\2\2%\3\2\2\2\2\'\3\2\2\2\2)"+
		"\3\2\2\2\2+\3\2\2\2\2-\3\2\2\2\2/\3\2\2\2\2\61\3\2\2\2\2\63\3\2\2\2\2"+
		"\65\3\2\2\2\2\67\3\2\2\2\29\3\2\2\2\2;\3\2\2\2\2=\3\2\2\2\2?\3\2\2\2\2"+
		"A\3\2\2\2\2C\3\2\2\2\2E\3\2\2\2\2G\3\2\2\2\2I\3\2\2\2\2K\3\2\2\2\2M\3"+
		"\2\2\2\2O\3\2\2\2\2Q\3\2\2\2\2S\3\2\2\2\2U\3\2\2\2\2W\3\2\2\2\2Y\3\2\2"+
		"\2\2[\3\2\2\2\2]\3\2\2\2\2_\3\2\2\2\2a\3\2\2\2\2c\3\2\2\2\2e\3\2\2\2\2"+
		"g\3\2\2\2\2i\3\2\2\2\2k\3\2\2\2\2m\3\2\2\2\2o\3\2\2\2\2q\3\2\2\2\2s\3"+
		"\2\2\2\2u\3\2\2\2\2w\3\2\2\2\2y\3\2\2\2\2{\3\2\2\2\2}\3\2\2\2\2\177\3"+
		"\2\2\2\2\u0081\3\2\2\2\2\u0083\3\2\2\2\2\u0085\3\2\2\2\2\u0087\3\2\2\2"+
		"\2\u0089\3\2\2\2\2\u008b\3\2\2\2\2\u008d\3\2\2\2\2\u008f\3\2\2\2\2\u0091"+
		"\3\2\2\2\2\u0093\3\2\2\2\2\u0095\3\2\2\2\2\u0097\3\2\2\2\2\u0099\3\2\2"+
		"\2\2\u009b\3\2\2\2\2\u009d\3\2\2\2\2\u009f\3\2\2\2\2\u00a1\3\2\2\2\2\u00a3"+
		"\3\2\2\2\2\u00a5\3\2\2\2\2\u00a7\3\2\2\2\2\u00a9\3\2\2\2\2\u00ab\3\2\2"+
		"\2\2\u00ad\3\2\2\2\2\u00af\3\2\2\2\2\u00b1\3\2\2\2\2\u00b3\3\2\2\2\2\u00b5"+
		"\3\2\2\2\2\u00b7\3\2\2\2\2\u00b9\3\2\2\2\2\u00bb\3\2\2\2\2\u00bd\3\2\2"+
		"\2\2\u00bf\3\2\2\2\2\u00c1\3\2\2\2\2\u00c3\3\2\2\2\2\u00c5\3\2\2\2\2\u00c7"+
		"\3\2\2\2\2\u00c9\3\2\2\2\2\u00cb\3\2\2\2\2\u00cd\3\2\2\2\2\u00cf\3\2\2"+
		"\2\2\u00d1\3\2\2\2\2\u00d3\3\2\2\2\2\u00d5\3\2\2\2\2\u00d7\3\2\2\2\2\u00d9"+
		"\3\2\2\2\2\u00db\3\2\2\2\2\u00dd\3\2\2\2\2\u00df\3\2\2\2\2\u00e1\3\2\2"+
		"\2\2\u00e3\3\2\2\2\2\u00e5\3\2\2\2\2\u00e7\3\2\2\2\2\u00e9\3\2\2\2\2\u00eb"+
		"\3\2\2\2\2\u00ed\3\2\2\2\2\u00ef\3\2\2\2\2\u00f1\3\2\2\2\2\u00f3\3\2\2"+
		"\2\3\u00f5\3\2\2\2\5\u0101\3\2\2\2\7\u0106\3\2\2\2\t\u0113\3\2\2\2\13"+
		"\u0117\3\2\2\2\r\u011f\3\2\2\2\17\u0121\3\2\2\2\21\u0123\3\2\2\2\23\u0125"+
		"\3\2\2\2\25\u0127\3\2\2\2\27\u012a\3\2\2\2\31\u012c\3\2\2\2\33\u0133\3"+
		"\2\2\2\35\u0135\3\2\2\2\37\u0137\3\2\2\2!\u0139\3\2\2\2#\u013c\3\2\2\2"+
		"%\u013f\3\2\2\2\'\u0141\3\2\2\2)\u0143\3\2\2\2+\u0145\3\2\2\2-\u0147\3"+
		"\2\2\2/\u0149\3\2\2\2\61\u014b\3\2\2\2\63\u014d\3\2\2\2\65\u0154\3\2\2"+
		"\2\67\u0159\3\2\2\29\u015f\3\2\2\2;\u0166\3\2\2\2=\u016c\3\2\2\2?\u0172"+
		"\3\2\2\2A\u0177\3\2\2\2C\u0180\3\2\2\2E\u0187\3\2\2\2G\u018c\3\2\2\2I"+
		"\u018f\3\2\2\2K\u0194\3\2\2\2M\u019a\3\2\2\2O\u019e\3\2\2\2Q\u01a5\3\2"+
		"\2\2S\u01ad\3\2\2\2U\u01b4\3\2\2\2W\u01bc\3\2\2\2Y\u01c0\3\2\2\2[\u01c8"+
		"\3\2\2\2]\u01d3\3\2\2\2_\u01d9\3\2\2\2a\u01e1\3\2\2\2c\u01e9\3\2\2\2e"+
		"\u01ed\3\2\2\2g\u01f5\3\2\2\2i\u01fb\3\2\2\2k\u0200\3\2\2\2m\u0207\3\2"+
		"\2\2o\u020f\3\2\2\2q\u0218\3\2\2\2s\u021d\3\2\2\2u\u0222\3\2\2\2w\u0229"+
		"\3\2\2\2y\u022e\3\2\2\2{\u0238\3\2\2\2}\u023d\3\2\2\2\177\u0245\3\2\2"+
		"\2\u0081\u024b\3\2\2\2\u0083\u024f\3\2\2\2\u0085\u0253\3\2\2\2\u0087\u0257"+
		"\3\2\2\2\u0089\u025b\3\2\2\2\u008b\u0260\3\2\2\2\u008d\u026a\3\2\2\2\u008f"+
		"\u0275\3\2\2\2\u0091\u027c\3\2\2\2\u0093\u0284\3\2\2\2\u0095\u0291\3\2"+
		"\2\2\u0097\u0298\3\2\2\2\u0099\u029c\3\2\2\2\u009b\u02a4\3\2\2\2\u009d"+
		"\u02ac\3\2\2\2\u009f\u02b9\3\2\2\2\u00a1\u02cb\3\2\2\2\u00a3\u02d2\3\2"+
		"\2\2\u00a5\u02d9\3\2\2\2\u00a7\u02df\3\2\2\2\u00a9\u02e5\3\2\2\2\u00ab"+
		"\u02eb\3\2\2\2\u00ad\u02f1\3\2\2\2\u00af\u02f6\3\2\2\2\u00b1\u02fa\3\2"+
		"\2\2\u00b3\u0301\3\2\2\2\u00b5\u030a\3\2\2\2\u00b7\u0313\3\2\2\2\u00b9"+
		"\u031a\3\2\2\2\u00bb\u0322\3\2\2\2\u00bd\u0328\3\2\2\2\u00bf\u032f\3\2"+
		"\2\2\u00c1\u0337\3\2\2\2\u00c3\u0343\3\2\2\2\u00c5\u034a\3\2\2\2\u00c7"+
		"\u0353\3\2\2\2\u00c9\u0356\3\2\2\2\u00cb\u035d\3\2\2\2\u00cd\u036a\3\2"+
		"\2\2\u00cf\u0378\3\2\2\2\u00d1\u0382\3\2\2\2\u00d3\u038e\3\2\2\2\u00d5"+
		"\u0394\3\2\2\2\u00d7\u039a\3\2\2\2\u00d9\u039f\3\2\2\2\u00db\u03a4\3\2"+
		"\2\2\u00dd\u03a9\3\2\2\2\u00df\u03af\3\2\2\2\u00e1\u03b4\3\2\2\2\u00e3"+
		"\u03b8\3\2\2\2\u00e5\u03bd\3\2\2\2\u00e7\u03c3\3\2\2\2\u00e9\u03c9\3\2"+
		"\2\2\u00eb\u03d0\3\2\2\2\u00ed\u03d4\3\2\2\2\u00ef\u03d7\3\2\2\2\u00f1"+
		"\u03da\3\2\2\2\u00f3\u03ea\3\2\2\2\u00f5\u00fb\7)\2\2\u00f6\u00fa\n\2"+
		"\2\2\u00f7\u00f8\7^\2\2\u00f8\u00fa\13\2\2\2\u00f9\u00f6\3\2\2\2\u00f9"+
		"\u00f7\3\2\2\2\u00fa\u00fd\3\2\2\2\u00fb\u00f9\3\2\2\2\u00fb\u00fc\3\2"+
		"\2\2\u00fc\u00fe\3\2\2\2\u00fd\u00fb\3\2\2\2\u00fe\u00ff\7)\2\2\u00ff"+
		"\4\3\2\2\2\u0100\u0102\t\3\2\2\u0101\u0100\3\2\2\2\u0102\u0103\3\2\2\2"+
		"\u0103\u0101\3\2\2\2\u0103\u0104\3\2\2\2\u0104\6\3\2\2\2\u0105\u0107\t"+
		"\3\2\2\u0106\u0105\3\2\2\2\u0107\u0108\3\2\2\2\u0108\u0106\3\2\2\2\u0108"+
		"\u0109\3\2\2\2\u0109\u0110\3\2\2\2\u010a\u010c\7\60\2\2\u010b\u010d\t"+
		"\3\2\2\u010c\u010b\3\2\2\2\u010d\u010e\3\2\2\2\u010e\u010c\3\2\2\2\u010e"+
		"\u010f\3\2\2\2\u010f\u0111\3\2\2\2\u0110\u010a\3\2\2\2\u0110\u0111\3\2"+
		"\2\2\u0111\b\3\2\2\2\u0112\u0114\t\3\2\2\u0113\u0112\3\2\2\2\u0114\u0115"+
		"\3\2\2\2\u0115\u0113\3\2\2\2\u0115\u0116\3\2\2\2\u0116\n\3\2\2\2\u0117"+
		"\u0118\7\62\2\2\u0118\u0119\7z\2\2\u0119\u011b\3\2\2\2\u011a\u011c\t\4"+
		"\2\2\u011b\u011a\3\2\2\2\u011c\u011d\3\2\2\2\u011d\u011b\3\2\2\2\u011d"+
		"\u011e\3\2\2\2\u011e\f\3\2\2\2\u011f\u0120\7-\2\2\u0120\16\3\2\2\2\u0121"+
		"\u0122\7/\2\2\u0122\20\3\2\2\2\u0123\u0124\7,\2\2\u0124\22\3\2\2\2\u0125"+
		"\u0126\7\61\2\2\u0126\24\3\2\2\2\u0127\u0128\7~\2\2\u0128\u0129\7~\2\2"+
		"\u0129\26\3\2\2\2\u012a\u012b\7?\2\2\u012b\30\3\2\2\2\u012c\u012d\7Q\2"+
		"\2\u012d\u012e\7T\2\2\u012e\32\3\2\2\2\u012f\u0130\7>\2\2\u0130\u0134"+
		"\7@\2\2\u0131\u0132\7#\2\2\u0132\u0134\7?\2\2\u0133\u012f\3\2\2\2\u0133"+
		"\u0131\3\2\2\2\u0134\34\3\2\2\2\u0135\u0136\7>\2\2\u0136\36\3\2\2\2\u0137"+
		"\u0138\7@\2\2\u0138 \3\2\2\2\u0139\u013a\7>\2\2\u013a\u013b\7?\2\2\u013b"+
		"\"\3\2\2\2\u013c\u013d\7@\2\2\u013d\u013e\7?\2\2\u013e$\3\2\2\2\u013f"+
		"\u0140\7*\2\2\u0140&\3\2\2\2\u0141\u0142\7+\2\2\u0142(\3\2\2\2\u0143\u0144"+
		"\7.\2\2\u0144*\3\2\2\2\u0145\u0146\7\60\2\2\u0146,\3\2\2\2\u0147\u0148"+
		"\7=\2\2\u0148.\3\2\2\2\u0149\u014a\7<\2\2\u014a\60\3\2\2\2\u014b\u014c"+
		"\7A\2\2\u014c\62\3\2\2\2\u014d\u014e\7U\2\2\u014e\u014f\7G\2\2\u014f\u0150"+
		"\7N\2\2\u0150\u0151\7G\2\2\u0151\u0152\7E\2\2\u0152\u0153\7V\2\2\u0153"+
		"\64\3\2\2\2\u0154\u0155\7H\2\2\u0155\u0156\7T\2\2\u0156\u0157\7Q\2\2\u0157"+
		"\u0158\7O\2\2\u0158\66\3\2\2\2\u0159\u015a\7Y\2\2\u015a\u015b\7J\2\2\u015b"+
		"\u015c\7G\2\2\u015c\u015d\7T\2\2\u015d\u015e\7G\2\2\u015e8\3\2\2\2\u015f"+
		"\u0160\7E\2\2\u0160\u0161\7T\2\2\u0161\u0162\7G\2\2\u0162\u0163\7C\2\2"+
		"\u0163\u0164\7V\2\2\u0164\u0165\7G\2\2\u0165:\3\2\2\2\u0166\u0167\7V\2"+
		"\2\u0167\u0168\7C\2\2\u0168\u0169\7D\2\2\u0169\u016a\7N\2\2\u016a\u016b"+
		"\7G\2\2\u016b<\3\2\2\2\u016c\u016d\7K\2\2\u016d\u016e\7P\2\2\u016e\u016f"+
		"\7F\2\2\u016f\u0170\7G\2\2\u0170\u0171\7Z\2\2\u0171>\3\2\2\2\u0172\u0173"+
		"\7X\2\2\u0173\u0174\7K\2\2\u0174\u0175\7G\2\2\u0175\u0176\7Y\2\2\u0176"+
		"@\3\2\2\2\u0177\u0178\7F\2\2\u0178\u0179\7C\2\2\u0179\u017a\7V\2\2\u017a"+
		"\u017b\7C\2\2\u017b\u017c\7D\2\2\u017c\u017d\7C\2\2\u017d\u017e\7U\2\2"+
		"\u017e\u017f\7G\2\2\u017fB\3\2\2\2\u0180\u0181\7U\2\2\u0181\u0182\7E\2"+
		"\2\u0182\u0183\7J\2\2\u0183\u0184\7G\2\2\u0184\u0185\7O\2\2\u0185\u0186"+
		"\7C\2\2\u0186D\3\2\2\2\u0187\u0188\7W\2\2\u0188\u0189\7U\2\2\u0189\u018a"+
		"\7G\2\2\u018a\u018b\7T\2\2\u018bF\3\2\2\2\u018c\u018d\7V\2\2\u018d\u018e"+
		"\7Q\2\2\u018eH\3\2\2\2\u018f\u0190\7F\2\2\u0190\u0191\7T\2\2\u0191\u0192"+
		"\7Q\2\2\u0192\u0193\7R\2\2\u0193J\3\2\2\2\u0194\u0195\7C\2\2\u0195\u0196"+
		"\7N\2\2\u0196\u0197\7V\2\2\u0197\u0198\7G\2\2\u0198\u0199\7T\2\2\u0199"+
		"L\3\2\2\2\u019a\u019b\7C\2\2\u019b\u019c\7F\2\2\u019c\u019d\7F\2\2\u019d"+
		"N\3\2\2\2\u019e\u019f\7E\2\2\u019f\u01a0\7Q\2\2\u01a0\u01a1\7N\2\2\u01a1"+
		"\u01a2\7W\2\2\u01a2\u01a3\7O\2\2\u01a3\u01a4\7P\2\2\u01a4P\3\2\2\2\u01a5"+
		"\u01a6\7F\2\2\u01a6\u01a7\7G\2\2\u01a7\u01a8\7H\2\2\u01a8\u01a9\7C\2\2"+
		"\u01a9\u01aa\7W\2\2\u01aa\u01ab\7N\2\2\u01ab\u01ac\7V\2\2\u01acR\3\2\2"+
		"\2\u01ad\u01ae\7W\2\2\u01ae\u01af\7P\2\2\u01af\u01b0\7K\2\2\u01b0\u01b1"+
		"\7S\2\2\u01b1\u01b2\7W\2\2\u01b2\u01b3\7G\2\2\u01b3T\3\2\2\2\u01b4\u01b5"+
		"\7R\2\2\u01b5\u01b6\7T\2\2\u01b6\u01b7\7K\2\2\u01b7\u01b8\7O\2\2\u01b8"+
		"\u01b9\7C\2\2\u01b9\u01ba\7T\2\2\u01ba\u01bb\7[\2\2\u01bbV\3\2\2\2\u01bc"+
		"\u01bd\7M\2\2\u01bd\u01be\7G\2\2\u01be\u01bf\7[\2\2\u01bfX\3\2\2\2\u01c0"+
		"\u01c1\7H\2\2\u01c1\u01c2\7Q\2\2\u01c2\u01c3\7T\2\2\u01c3\u01c4\7G\2\2"+
		"\u01c4\u01c5\7K\2\2\u01c5\u01c6\7I\2\2\u01c6\u01c7\7P\2\2\u01c7Z\3\2\2"+
		"\2\u01c8\u01c9\7T\2\2\u01c9\u01ca\7G\2\2\u01ca\u01cb\7H\2\2\u01cb\u01cc"+
		"\7G\2\2\u01cc\u01cd\7T\2\2\u01cd\u01ce\7G\2\2\u01ce\u01cf\7P\2\2\u01cf"+
		"\u01d0\7E\2\2\u01d0\u01d1\7G\2\2\u01d1\u01d2\7U\2\2\u01d2\\\3\2\2\2\u01d3"+
		"\u01d4\7E\2\2\u01d4\u01d5\7J\2\2\u01d5\u01d6\7G\2\2\u01d6\u01d7\7E\2\2"+
		"\u01d7\u01d8\7M\2\2\u01d8^\3\2\2\2\u01d9\u01da\7P\2\2\u01da\u01db\7W\2"+
		"\2\u01db\u01dc\7O\2\2\u01dc\u01dd\7G\2\2\u01dd\u01de\7T\2\2\u01de\u01df"+
		"\7K\2\2\u01df\u01e0\7E\2\2\u01e0`\3\2\2\2\u01e1\u01e2\7F\2\2\u01e2\u01e3"+
		"\7G\2\2\u01e3\u01e4\7E\2\2\u01e4\u01e5\7K\2\2\u01e5\u01e6\7O\2\2\u01e6"+
		"\u01e7\7C\2\2\u01e7\u01e8\7N\2\2\u01e8b\3\2\2\2\u01e9\u01ea\7K\2\2\u01ea"+
		"\u01eb\7P\2\2\u01eb\u01ec\7V\2\2\u01ecd\3\2\2\2\u01ed\u01ee\7K\2\2\u01ee"+
		"\u01ef\7P\2\2\u01ef\u01f0\7V\2\2\u01f0\u01f1\7G\2\2\u01f1\u01f2\7I\2\2"+
		"\u01f2\u01f3\7G\2\2\u01f3\u01f4\7T\2\2\u01f4f\3\2\2\2\u01f5\u01f6\7H\2"+
		"\2\u01f6\u01f7\7N\2\2\u01f7\u01f8\7Q\2\2\u01f8\u01f9\7C\2\2\u01f9\u01fa"+
		"\7V\2\2\u01fah\3\2\2\2\u01fb\u01fc\7T\2\2\u01fc\u01fd\7G\2\2\u01fd\u01fe"+
		"\7C\2\2\u01fe\u01ff\7N\2\2\u01ffj\3\2\2\2\u0200\u0201\7F\2\2\u0201\u0202"+
		"\7Q\2\2\u0202\u0203\7W\2\2\u0203\u0204\7D\2\2\u0204\u0205\7N\2\2\u0205"+
		"\u0206\7G\2\2\u0206l\3\2\2\2\u0207\u0208\7X\2\2\u0208\u0209\7C\2\2\u0209"+
		"\u020a\7T\2\2\u020a\u020b\7E\2\2\u020b\u020c\7J\2\2\u020c\u020d\7C\2\2"+
		"\u020d\u020e\7T\2\2\u020en\3\2\2\2\u020f\u0210\7X\2\2\u0210\u0211\7C\2"+
		"\2\u0211\u0212\7T\2\2\u0212\u0213\7E\2\2\u0213\u0214\7J\2\2\u0214\u0215"+
		"\7C\2\2\u0215\u0216\7T\2\2\u0216\u0217\7\64\2\2\u0217p\3\2\2\2\u0218\u0219"+
		"\7E\2\2\u0219\u021a\7J\2\2\u021a\u021b\7C\2\2\u021b\u021c\7T\2\2\u021c"+
		"r\3\2\2\2\u021d\u021e\7V\2\2\u021e\u021f\7G\2\2\u021f\u0220\7Z\2\2\u0220"+
		"\u0221\7V\2\2\u0221t\3\2\2\2\u0222\u0223\7U\2\2\u0223\u0224\7V\2\2\u0224"+
		"\u0225\7T\2\2\u0225\u0226\7K\2\2\u0226\u0227\7P\2\2\u0227\u0228\7I\2\2"+
		"\u0228v\3\2\2\2\u0229\u022a\7F\2\2\u022a\u022b\7C\2\2\u022b\u022c\7V\2"+
		"\2\u022c\u022d\7G\2\2\u022dx\3\2\2\2\u022e\u022f\7V\2\2\u022f\u0230\7"+
		"K\2\2\u0230\u0231\7O\2\2\u0231\u0232\7G\2\2\u0232\u0233\7U\2\2\u0233\u0234"+
		"\7V\2\2\u0234\u0235\7C\2\2\u0235\u0236\7O\2\2\u0236\u0237\7R\2\2\u0237"+
		"z\3\2\2\2\u0238\u0239\7V\2\2\u0239\u023a\7K\2\2\u023a\u023b\7O\2\2\u023b"+
		"\u023c\7G\2\2\u023c|\3\2\2\2\u023d\u023e\7D\2\2\u023e\u023f\7Q\2\2\u023f"+
		"\u0240\7Q\2\2\u0240\u0241\7N\2\2\u0241\u0242\7G\2\2\u0242\u0243\7C\2\2"+
		"\u0243\u0244\7P\2\2\u0244~\3\2\2\2\u0245\u0246\7E\2\2\u0246\u0247\7Q\2"+
		"\2\u0247\u0248\7W\2\2\u0248\u0249\7P\2\2\u0249\u024a\7V\2\2\u024a\u0080"+
		"\3\2\2\2\u024b\u024c\7U\2\2\u024c\u024d\7W\2\2\u024d\u024e\7O\2\2\u024e"+
		"\u0082\3\2\2\2\u024f\u0250\7C\2\2\u0250\u0251\7X\2\2\u0251\u0252\7I\2"+
		"\2\u0252\u0084\3\2\2\2\u0253\u0254\7O\2\2\u0254\u0255\7K\2\2\u0255\u0256"+
		"\7P\2\2\u0256\u0086\3\2\2\2\u0257\u0258\7O\2\2\u0258\u0259\7C\2\2\u0259"+
		"\u025a\7Z\2\2\u025a\u0088\3\2\2\2\u025b\u025c\7Q\2\2\u025c\u025d\7X\2"+
		"\2\u025d\u025e\7G\2\2\u025e\u025f\7T\2\2\u025f\u008a\3\2\2\2\u0260\u0261"+
		"\7R\2\2\u0261\u0262\7C\2\2\u0262\u0263\7T\2\2\u0263\u0264\7V\2\2\u0264"+
		"\u0265\7K\2\2\u0265\u0266\7V\2\2\u0266\u0267\7K\2\2\u0267\u0268\7Q\2\2"+
		"\u0268\u0269\7P\2\2\u0269\u008c\3\2\2\2\u026a\u026b\7T\2\2\u026b\u026c"+
		"\7Q\2\2\u026c\u026d\7Y\2\2\u026d\u026e\7a\2\2\u026e\u026f\7P\2\2\u026f"+
		"\u0270\7W\2\2\u0270\u0271\7O\2\2\u0271\u0272\7D\2\2\u0272\u0273\7G\2\2"+
		"\u0273\u0274\7T\2\2\u0274\u008e\3\2\2\2\u0275\u0276\7T\2\2\u0276\u0277"+
		"\7Q\2\2\u0277\u0278\7Y\2\2\u0278\u0279\7P\2\2\u0279\u027a\7W\2\2\u027a"+
		"\u027b\7O\2\2\u027b\u0090\3\2\2\2\u027c\u027d\7U\2\2\u027d\u027e\7[\2"+
		"\2\u027e\u027f\7U\2\2\u027f\u0280\7F\2\2\u0280\u0281\7C\2\2\u0281\u0282"+
		"\7V\2\2\u0282\u0283\7G\2\2\u0283\u0092\3\2\2\2\u0284\u0285\7U\2\2\u0285"+
		"\u0286\7[\2\2\u0286\u0287\7U\2\2\u0287\u0288\7V\2\2\u0288\u0289\7K\2\2"+
		"\u0289\u028a\7O\2\2\u028a\u028b\7G\2\2\u028b\u028c\7U\2\2\u028c\u028d"+
		"\7V\2\2\u028d\u028e\7C\2\2\u028e\u028f\7O\2\2\u028f\u0290\7R\2\2\u0290"+
		"\u0094\3\2\2\2\u0291\u0292\7F\2\2\u0292\u0293\7G\2\2\u0293\u0294\7E\2"+
		"\2\u0294\u0295\7Q\2\2\u0295\u0296\7F\2\2\u0296\u0297\7G\2\2\u0297\u0096"+
		"\3\2\2\2\u0298\u0299\7P\2\2\u0299\u029a\7X\2\2\u029a\u029b\7N\2\2\u029b"+
		"\u0098\3\2\2\2\u029c\u029d\7V\2\2\u029d\u029e\7Q\2\2\u029e\u029f\7a\2"+
		"\2\u029f\u02a0\7E\2\2\u02a0\u02a1\7J\2\2\u02a1\u02a2\7C\2\2\u02a2\u02a3"+
		"\7T\2\2\u02a3\u009a\3\2\2\2\u02a4\u02a5\7V\2\2\u02a5\u02a6\7Q\2\2\u02a6"+
		"\u02a7\7a\2\2\u02a7\u02a8\7F\2\2\u02a8\u02a9\7C\2\2\u02a9\u02aa\7V\2\2"+
		"\u02aa\u02ab\7G\2\2\u02ab\u009c\3\2\2\2\u02ac\u02ad\7E\2\2\u02ad\u02ae"+
		"\7W\2\2\u02ae\u02af\7T\2\2\u02af\u02b0\7T\2\2\u02b0\u02b1\7G\2\2\u02b1"+
		"\u02b2\7P\2\2\u02b2\u02b3\7V\2\2\u02b3\u02b4\7a\2\2\u02b4\u02b5\7F\2\2"+
		"\u02b5\u02b6\7C\2\2\u02b6\u02b7\7V\2\2\u02b7\u02b8\7G\2\2\u02b8\u009e"+
		"\3\2\2\2\u02b9\u02ba\7E\2\2\u02ba\u02bb\7W\2\2\u02bb\u02bc\7T\2\2\u02bc"+
		"\u02bd\7T\2\2\u02bd\u02be\7G\2\2\u02be\u02bf\7P\2\2\u02bf\u02c0\7V\2\2"+
		"\u02c0\u02c1\7a\2\2\u02c1\u02c2\7V\2\2\u02c2\u02c3\7K\2\2\u02c3\u02c4"+
		"\7O\2\2\u02c4\u02c5\7G\2\2\u02c5\u02c6\7U\2\2\u02c6\u02c7\7V\2\2\u02c7"+
		"\u02c8\7C\2\2\u02c8\u02c9\7O\2\2\u02c9\u02ca\7R\2\2\u02ca\u00a0\3\2\2"+
		"\2\u02cb\u02cc\7U\2\2\u02cc\u02cd\7W\2\2\u02cd\u02ce\7D\2\2\u02ce\u02cf"+
		"\7U\2\2\u02cf\u02d0\7V\2\2\u02d0\u02d1\7T\2\2\u02d1\u00a2\3\2\2\2\u02d2"+
		"\u02d3\7N\2\2\u02d3\u02d4\7G\2\2\u02d4\u02d5\7P\2\2\u02d5\u02d6\7I\2\2"+
		"\u02d6\u02d7\7V\2\2\u02d7\u02d8\7J\2\2\u02d8\u00a4\3\2\2\2\u02d9\u02da"+
		"\7W\2\2\u02da\u02db\7R\2\2\u02db\u02dc\7R\2\2\u02dc\u02dd\7G\2\2\u02dd"+
		"\u02de\7T\2\2\u02de\u00a6\3\2\2\2\u02df\u02e0\7N\2\2\u02e0\u02e1\7Q\2"+
		"\2\u02e1\u02e2\7Y\2\2\u02e2\u02e3\7G\2\2\u02e3\u02e4\7T\2\2\u02e4\u00a8"+
		"\3\2\2\2\u02e5\u02e6\7T\2\2\u02e6\u02e7\7Q\2\2\u02e7\u02e8\7W\2\2\u02e8"+
		"\u02e9\7P\2\2\u02e9\u02ea\7F\2\2\u02ea\u00aa\3\2\2\2\u02eb\u02ec\7H\2"+
		"\2\u02ec\u02ed\7N\2\2\u02ed\u02ee\7Q\2\2\u02ee\u02ef\7Q\2\2\u02ef\u02f0"+
		"\7T\2\2\u02f0\u00ac\3\2\2\2\u02f1\u02f2\7E\2\2\u02f2\u02f3\7G\2\2\u02f3"+
		"\u02f4\7K\2\2\u02f4\u02f5\7N\2\2\u02f5\u00ae\3\2\2\2\u02f6\u02f7\7C\2"+
		"\2\u02f7\u02f8\7D\2\2\u02f8\u02f9\7U\2\2\u02f9\u00b0\3\2\2\2\u02fa\u02fb"+
		"\7P\2\2\u02fb\u02fc\7W\2\2\u02fc\u02fd\7N\2\2\u02fd\u02fe\7N\2\2\u02fe"+
		"\u02ff\7K\2\2\u02ff\u0300\7H\2\2\u0300\u00b2\3\2\2\2\u0301\u0302\7E\2"+
		"\2\u0302\u0303\7Q\2\2\u0303\u0304\7C\2\2\u0304\u0305\7N\2\2\u0305\u0306"+
		"\7G\2\2\u0306\u0307\7U\2\2\u0307\u0308\7E\2\2\u0308\u0309\7G\2\2\u0309"+
		"\u00b4\3\2\2\2\u030a\u030b\7V\2\2\u030b\u030c\7T\2\2\u030c\u030d\7W\2"+
		"\2\u030d\u030e\7P\2\2\u030e\u030f\7E\2\2\u030f\u0310\7C\2\2\u0310\u0311"+
		"\7V\2\2\u0311\u0312\7G\2\2\u0312\u00b6\3\2\2\2\u0313\u0314\7T\2\2\u0314"+
		"\u0315\7G\2\2\u0315\u0316\7P\2\2\u0316\u0317\7C\2\2\u0317\u0318\7O\2\2"+
		"\u0318\u0319\7G\2\2\u0319\u00b8\3\2\2\2\u031a\u031b\7T\2\2\u031b\u031c"+
		"\7G\2\2\u031c\u031d\7R\2\2\u031d\u031e\7N\2\2\u031e\u031f\7C\2\2\u031f"+
		"\u0320\7E\2\2\u0320\u0321\7G\2\2\u0321\u00ba\3\2\2\2\u0322\u0323\7I\2"+
		"\2\u0323\u0324\7T\2\2\u0324\u0325\7C\2\2\u0325\u0326\7P\2\2\u0326\u0327"+
		"\7V\2\2\u0327\u00bc\3\2\2\2\u0328\u0329\7T\2\2\u0329\u032a\7G\2\2\u032a"+
		"\u032b\7X\2\2\u032b\u032c\7Q\2\2\u032c\u032d\7M\2\2\u032d\u032e\7G\2\2"+
		"\u032e\u00be\3\2\2\2\u032f\u0330\7E\2\2\u0330\u0331\7Q\2\2\u0331\u0332"+
		"\7O\2\2\u0332\u0333\7O\2\2\u0333\u0334\7G\2\2\u0334\u0335\7P\2\2\u0335"+
		"\u0336\7V\2\2\u0336\u00c0\3\2\2\2\u0337\u0338\7V\2\2\u0338\u0339\7T\2"+
		"\2\u0339\u033a\7C\2\2\u033a\u033b\7P\2\2\u033b\u033c\7U\2\2\u033c\u033d"+
		"\7C\2\2\u033d\u033e\7E\2\2\u033e\u033f\7V\2\2\u033f\u0340\7K\2\2\u0340"+
		"\u0341\7Q\2\2\u0341\u0342\7P\2\2\u0342\u00c2\3\2\2\2\u0343\u0344\7E\2"+
		"\2\u0344\u0345\7Q\2\2\u0345\u0346\7O\2\2\u0346\u0347\7O\2\2\u0347\u0348"+
		"\7K\2\2\u0348\u0349\7V\2\2\u0349\u00c4\3\2\2\2\u034a\u034b\7T\2\2\u034b"+
		"\u034c\7Q\2\2\u034c\u034d\7N\2\2\u034d\u034e\7N\2\2\u034e\u034f\7D\2\2"+
		"\u034f\u0350\7C\2\2\u0350\u0351\7E\2\2\u0351\u0352\7M\2\2\u0352\u00c6"+
		"\3\2\2\2\u0353\u0354\7K\2\2\u0354\u0355\7H\2\2\u0355\u00c8\3\2\2\2\u0356"+
		"\u0357\7G\2\2\u0357\u0358\7Z\2\2\u0358\u0359\7K\2\2\u0359\u035a\7U\2\2"+
		"\u035a\u035b\7V\2\2\u035b\u035c\7U\2\2\u035c\u00ca\3\2\2\2\u035d\u035e"+
		"\7O\2\2\u035e\u035f\7C\2\2\u035f\u0360\7V\2\2\u0360\u0361\7G\2\2\u0361"+
		"\u0362\7T\2\2\u0362\u0363\7K\2\2\u0363\u0364\7C\2\2\u0364\u0365\7N\2\2"+
		"\u0365\u0366\7K\2\2\u0366\u0367\7\\\2\2\u0367\u0368\7G\2\2\u0368\u0369"+
		"\7F\2\2\u0369\u00cc\3\2\2\2\u036a\u036b\7K\2\2\u036b\u036c\7H\2\2\u036c"+
		"\u036d\3\2\2\2\u036d\u036e\7P\2\2\u036e\u036f\7Q\2\2\u036f\u0370\7V\2"+
		"\2\u0370\u0371\3\2\2\2\u0371\u0372\7G\2\2\u0372\u0373\7Z\2\2\u0373\u0374"+
		"\7K\2\2\u0374\u0375\7U\2\2\u0375\u0376\7V\2\2\u0376\u0377\7U\2\2\u0377"+
		"\u00ce\3\2\2\2\u0378\u0379\7K\2\2\u0379\u037a\7H\2\2\u037a\u037b\3\2\2"+
		"\2\u037b\u037c\7G\2\2\u037c\u037d\7Z\2\2\u037d\u037e\7K\2\2\u037e\u037f"+
		"\7U\2\2\u037f\u0380\7V\2\2\u0380\u0381\7U\2\2\u0381\u00d0\3\2\2\2\u0382"+
		"\u0383\7K\2\2\u0383\u0384\7H\2\2\u0384\u0385\3\2\2\2\u0385\u0386\7F\2"+
		"\2\u0386\u0387\7G\2\2\u0387\u0388\7H\2\2\u0388\u0389\7G\2\2\u0389\u038a"+
		"\7T\2\2\u038a\u038b\7T\2\2\u038b\u038c\7G\2\2\u038c\u038d\7F\2\2\u038d"+
		"\u00d2\3\2\2\2\u038e\u038f\7H\2\2\u038f\u0390\7K\2\2\u0390\u0391\7T\2"+
		"\2\u0391\u0392\7U\2\2\u0392\u0393\7V\2\2\u0393\u00d4\3\2\2\2\u0394\u0395"+
		"\7H\2\2\u0395\u0396\7G\2\2\u0396\u0397\7V\2\2\u0397\u0398\7E\2\2\u0398"+
		"\u0399\7J\2\2\u0399\u00d6\3\2\2\2\u039a\u039b\7T\2\2\u039b\u039c\7Q\2"+
		"\2\u039c\u039d\7Y\2\2\u039d\u039e\7U\2\2\u039e\u00d8\3\2\2\2\u039f\u03a0"+
		"\7Q\2\2\u03a0\u03a1\7P\2\2\u03a1\u03a2\7N\2\2\u03a2\u03a3\7[\2\2\u03a3"+
		"\u00da\3\2\2\2\u03a4\u03a5\7V\2\2\u03a5\u03a6\7T\2\2\u03a6\u03a7\7W\2"+
		"\2\u03a7\u03a8\7G\2\2\u03a8\u00dc\3\2\2\2\u03a9\u03aa\7H\2\2\u03aa\u03ab"+
		"\7C\2\2\u03ab\u03ac\7N\2\2\u03ac\u03ad\7U\2\2\u03ad\u03ae\7G\2\2\u03ae"+
		"\u00de\3\2\2\2\u03af\u03b0\7P\2\2\u03b0\u03b1\7W\2\2\u03b1\u03b2\7N\2"+
		"\2\u03b2\u03b3\7N\2\2\u03b3\u00e0\3\2\2\2\u03b4\u03b5\7C\2\2\u03b5\u03b6"+
		"\7U\2\2\u03b6\u03b7\7E\2\2\u03b7\u00e2\3\2\2\2\u03b8\u03b9\7F\2\2\u03b9"+
		"\u03ba\7G\2\2\u03ba\u03bb\7U\2\2\u03bb\u03bc\7E\2\2\u03bc\u00e4\3\2\2"+
		"\2\u03bd\u03be\7N\2\2\u03be\u03bf\7K\2\2\u03bf\u03c0\7O\2\2\u03c0\u03c1"+
		"\7K\2\2\u03c1\u03c2\7V\2\2\u03c2\u00e6\3\2\2\2\u03c3\u03c4\7Q\2\2\u03c4"+
		"\u03c5\7T\2\2\u03c5\u03c6\7F\2\2\u03c6\u03c7\7G\2\2\u03c7\u03c8\7T\2\2"+
		"\u03c8\u00e8\3\2\2\2\u03c9\u03cd\t\5\2\2\u03ca\u03cc\t\6\2\2\u03cb\u03ca"+
		"\3\2\2\2\u03cc\u03cf\3\2\2\2\u03cd\u03cb\3\2\2\2\u03cd\u03ce\3\2\2\2\u03ce"+
		"\u00ea\3\2\2\2\u03cf\u03cd\3\2\2\2\u03d0\u03d1\7C\2\2\u03d1\u03d2\7P\2"+
		"\2\u03d2\u03d3\7F\2\2\u03d3\u00ec\3\2\2\2\u03d4\u03d5\7C\2\2\u03d5\u03d6"+
		"\7U\2\2\u03d6\u00ee\3\2\2\2\u03d7\u03d8\7D\2\2\u03d8\u03d9\7[\2\2\u03d9"+
		"\u00f0\3\2\2\2\u03da\u03db\7K\2\2\u03db\u03dc\7H\2\2\u03dc\u03dd\3\2\2"+
		"\2\u03dd\u03de\7P\2\2\u03de\u03df\7Q\2\2\u03df\u03e0\7V\2\2\u03e0\u03e1"+
		"\3\2\2\2\u03e1\u03e2\7F\2\2\u03e2\u03e3\7G\2\2\u03e3\u03e4\7H\2\2\u03e4"+
		"\u03e5\7G\2\2\u03e5\u03e6\7T\2\2\u03e6\u03e7\7T\2\2\u03e7\u03e8\7G\2\2"+
		"\u03e8\u03e9\7F\2\2\u03e9\u00f2\3\2\2\2\u03ea\u03eb\7a\2\2\u03eb\u03ec"+
		"\7a\2\2\u03ec\u03ed\7G\2\2\u03ed\u03ee\7Q\2\2\u03ee\u03ef\7H\2\2\u03ef"+
		"\u03f0\7a\2\2\u03f0\u03f1\7a\2\2\u03f1\u00f4\3\2\2\2\r\2\u00f9\u00fb\u0103"+
		"\u0108\u010e\u0110\u0115\u011d\u0133\u03cd\2";
	public static final ATN _ATN =
		new ATNDeserializer().deserialize(_serializedATN.toCharArray());
	static {
		_decisionToDFA = new DFA[_ATN.getNumberOfDecisions()];
		for (int i = 0; i < _ATN.getNumberOfDecisions(); i++) {
			_decisionToDFA[i] = new DFA(_ATN.getDecisionState(i), i);
		}
	}
}