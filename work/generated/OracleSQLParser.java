// Generated from OracleSQL.g4 by ANTLR 4.9.2
import org.antlr.v4.runtime.atn.*;
import org.antlr.v4.runtime.dfa.DFA;
import org.antlr.v4.runtime.*;
import org.antlr.v4.runtime.misc.*;
import org.antlr.v4.runtime.tree.*;
import java.util.List;
import java.util.Iterator;
import java.util.ArrayList;

@SuppressWarnings({"all", "warnings", "unchecked", "unused", "cast"})
public class OracleSQLParser extends Parser {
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
	public static final int
		RULE_statement = 0, RULE_commitStmt = 1, RULE_rollbackStmt = 2, RULE_selectStmt = 3, 
		RULE_selectList = 4, RULE_selectItem = 5, RULE_fromClause = 6, RULE_tableRef = 7, 
		RULE_alias = 8, RULE_whereClause = 9, RULE_wherePredicate = 10, RULE_conditionExpr = 11, 
		RULE_orderByList = 12, RULE_orderByItem = 13, RULE_limitClause = 14, RULE_fetchClause = 15, 
		RULE_integer = 16, RULE_primary = 17, RULE_expr = 18, RULE_opExprSuffix = 19, 
		RULE_numberLiteral = 20, RULE_floatLiteral = 21, RULE_stringLiteral = 22, 
		RULE_trueLiteral = 23, RULE_falseLiteral = 24, RULE_sysdateLiteral = 25, 
		RULE_currentDateLiteral = 26, RULE_currentTimestampLiteral = 27, RULE_rownumLiteral = 28, 
		RULE_nullLiteral = 29, RULE_bindLiteral = 30;
	private static String[] makeRuleNames() {
		return new String[] {
			"statement", "commitStmt", "rollbackStmt", "selectStmt", "selectList", 
			"selectItem", "fromClause", "tableRef", "alias", "whereClause", "wherePredicate", 
			"conditionExpr", "orderByList", "orderByItem", "limitClause", "fetchClause", 
			"integer", "primary", "expr", "opExprSuffix", "numberLiteral", "floatLiteral", 
			"stringLiteral", "trueLiteral", "falseLiteral", "sysdateLiteral", "currentDateLiteral", 
			"currentTimestampLiteral", "rownumLiteral", "nullLiteral", "bindLiteral"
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

	@Override
	public String getGrammarFileName() { return "OracleSQL.g4"; }

	@Override
	public String[] getRuleNames() { return ruleNames; }

	@Override
	public String getSerializedATN() { return _serializedATN; }

	@Override
	public ATN getATN() { return _ATN; }

	public OracleSQLParser(TokenStream input) {
		super(input);
		_interp = new ParserATNSimulator(this,_ATN,_decisionToDFA,_sharedContextCache);
	}

	public static class StatementContext extends ParserRuleContext {
		public SelectStmtContext selectStmt() {
			return getRuleContext(SelectStmtContext.class,0);
		}
		public CommitStmtContext commitStmt() {
			return getRuleContext(CommitStmtContext.class,0);
		}
		public RollbackStmtContext rollbackStmt() {
			return getRuleContext(RollbackStmtContext.class,0);
		}
		public StatementContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_statement; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterStatement(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitStatement(this);
		}
	}

	public final StatementContext statement() throws RecognitionException {
		StatementContext _localctx = new StatementContext(_ctx, getState());
		enterRule(_localctx, 0, RULE_statement);
		try {
			setState(65);
			_errHandler.sync(this);
			switch (_input.LA(1)) {
			case SELECT:
				enterOuterAlt(_localctx, 1);
				{
				setState(62);
				selectStmt();
				}
				break;
			case COMMIT:
				enterOuterAlt(_localctx, 2);
				{
				setState(63);
				commitStmt();
				}
				break;
			case ROLLBACK:
				enterOuterAlt(_localctx, 3);
				{
				setState(64);
				rollbackStmt();
				}
				break;
			default:
				throw new NoViableAltException(this);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class CommitStmtContext extends ParserRuleContext {
		public TerminalNode COMMIT() { return getToken(OracleSQLParser.COMMIT, 0); }
		public CommitStmtContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_commitStmt; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterCommitStmt(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitCommitStmt(this);
		}
	}

	public final CommitStmtContext commitStmt() throws RecognitionException {
		CommitStmtContext _localctx = new CommitStmtContext(_ctx, getState());
		enterRule(_localctx, 2, RULE_commitStmt);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(67);
			match(COMMIT);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class RollbackStmtContext extends ParserRuleContext {
		public TerminalNode ROLLBACK() { return getToken(OracleSQLParser.ROLLBACK, 0); }
		public RollbackStmtContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_rollbackStmt; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterRollbackStmt(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitRollbackStmt(this);
		}
	}

	public final RollbackStmtContext rollbackStmt() throws RecognitionException {
		RollbackStmtContext _localctx = new RollbackStmtContext(_ctx, getState());
		enterRule(_localctx, 4, RULE_rollbackStmt);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(69);
			match(ROLLBACK);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class SelectStmtContext extends ParserRuleContext {
		public TerminalNode SELECT() { return getToken(OracleSQLParser.SELECT, 0); }
		public SelectListContext selectList() {
			return getRuleContext(SelectListContext.class,0);
		}
		public TerminalNode FROM() { return getToken(OracleSQLParser.FROM, 0); }
		public FromClauseContext fromClause() {
			return getRuleContext(FromClauseContext.class,0);
		}
		public WhereClauseContext whereClause() {
			return getRuleContext(WhereClauseContext.class,0);
		}
		public OrderByListContext orderByList() {
			return getRuleContext(OrderByListContext.class,0);
		}
		public LimitClauseContext limitClause() {
			return getRuleContext(LimitClauseContext.class,0);
		}
		public FetchClauseContext fetchClause() {
			return getRuleContext(FetchClauseContext.class,0);
		}
		public SelectStmtContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_selectStmt; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterSelectStmt(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitSelectStmt(this);
		}
	}

	public final SelectStmtContext selectStmt() throws RecognitionException {
		SelectStmtContext _localctx = new SelectStmtContext(_ctx, getState());
		enterRule(_localctx, 6, RULE_selectStmt);
		int _la;
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(71);
			match(SELECT);
			setState(72);
			selectList();
			setState(73);
			match(FROM);
			setState(74);
			fromClause();
			setState(76);
			_errHandler.sync(this);
			_la = _input.LA(1);
			if ((((_la) & ~0x3f) == 0 && ((1L << _la) & ((1L << DIGITS) | (1L << FLOAT_VAL) | (1L << COLON) | (1L << QUESTION) | (1L << INTEGER) | (1L << STRING))) != 0) || ((((_la - 71)) & ~0x3f) == 0 && ((1L << (_la - 71)) & ((1L << (ROWNUM - 71)) | (1L << (SYSDATE - 71)) | (1L << (CURRENT_DATE - 71)) | (1L << (CURRENT_TIMESTAMP - 71)) | (1L << (TRUE - 71)) | (1L << (FALSE - 71)) | (1L << (NULL - 71)) | (1L << (ID - 71)) | (1L << (AND - 71)))) != 0)) {
				{
				setState(75);
				whereClause();
				}
			}

			setState(79);
			_errHandler.sync(this);
			_la = _input.LA(1);
			if (_la==ORDER) {
				{
				setState(78);
				orderByList();
				}
			}

			setState(83);
			_errHandler.sync(this);
			switch (_input.LA(1)) {
			case LIMIT:
				{
				setState(81);
				limitClause();
				}
				break;
			case FETCH:
				{
				setState(82);
				fetchClause();
				}
				break;
			case EOF:
				break;
			default:
				break;
			}
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class SelectListContext extends ParserRuleContext {
		public List<SelectItemContext> selectItem() {
			return getRuleContexts(SelectItemContext.class);
		}
		public SelectItemContext selectItem(int i) {
			return getRuleContext(SelectItemContext.class,i);
		}
		public List<TerminalNode> COMMA() { return getTokens(OracleSQLParser.COMMA); }
		public TerminalNode COMMA(int i) {
			return getToken(OracleSQLParser.COMMA, i);
		}
		public SelectListContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_selectList; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterSelectList(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitSelectList(this);
		}
	}

	public final SelectListContext selectList() throws RecognitionException {
		SelectListContext _localctx = new SelectListContext(_ctx, getState());
		enterRule(_localctx, 8, RULE_selectList);
		int _la;
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(93);
			_errHandler.sync(this);
			_la = _input.LA(1);
			if ((((_la) & ~0x3f) == 0 && ((1L << _la) & ((1L << DIGITS) | (1L << FLOAT_VAL) | (1L << STAR) | (1L << COLON) | (1L << QUESTION) | (1L << INTEGER) | (1L << STRING))) != 0) || ((((_la - 71)) & ~0x3f) == 0 && ((1L << (_la - 71)) & ((1L << (ROWNUM - 71)) | (1L << (SYSDATE - 71)) | (1L << (CURRENT_DATE - 71)) | (1L << (CURRENT_TIMESTAMP - 71)) | (1L << (TRUE - 71)) | (1L << (FALSE - 71)) | (1L << (NULL - 71)) | (1L << (ID - 71)))) != 0)) {
				{
				setState(85);
				selectItem();
				setState(90);
				_errHandler.sync(this);
				_la = _input.LA(1);
				while (_la==COMMA) {
					{
					{
					setState(86);
					match(COMMA);
					setState(87);
					selectItem();
					}
					}
					setState(92);
					_errHandler.sync(this);
					_la = _input.LA(1);
				}
				}
			}

			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class SelectItemContext extends ParserRuleContext {
		public TerminalNode STAR() { return getToken(OracleSQLParser.STAR, 0); }
		public ExprContext expr() {
			return getRuleContext(ExprContext.class,0);
		}
		public TerminalNode AS() { return getToken(OracleSQLParser.AS, 0); }
		public TerminalNode ID() { return getToken(OracleSQLParser.ID, 0); }
		public TerminalNode DOT() { return getToken(OracleSQLParser.DOT, 0); }
		public SelectItemContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_selectItem; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterSelectItem(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitSelectItem(this);
		}
	}

	public final SelectItemContext selectItem() throws RecognitionException {
		SelectItemContext _localctx = new SelectItemContext(_ctx, getState());
		enterRule(_localctx, 10, RULE_selectItem);
		try {
			setState(104);
			_errHandler.sync(this);
			switch ( getInterpreter().adaptivePredict(_input,6,_ctx) ) {
			case 1:
				enterOuterAlt(_localctx, 1);
				{
				setState(95);
				match(STAR);
				}
				break;
			case 2:
				enterOuterAlt(_localctx, 2);
				{
				setState(96);
				expr();
				setState(97);
				match(AS);
				setState(98);
				match(ID);
				}
				break;
			case 3:
				enterOuterAlt(_localctx, 3);
				{
				setState(100);
				expr();
				}
				break;
			case 4:
				enterOuterAlt(_localctx, 4);
				{
				setState(101);
				match(ID);
				setState(102);
				match(DOT);
				setState(103);
				match(STAR);
				}
				break;
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class FromClauseContext extends ParserRuleContext {
		public List<TableRefContext> tableRef() {
			return getRuleContexts(TableRefContext.class);
		}
		public TableRefContext tableRef(int i) {
			return getRuleContext(TableRefContext.class,i);
		}
		public List<TerminalNode> COMMA() { return getTokens(OracleSQLParser.COMMA); }
		public TerminalNode COMMA(int i) {
			return getToken(OracleSQLParser.COMMA, i);
		}
		public FromClauseContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_fromClause; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterFromClause(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitFromClause(this);
		}
	}

	public final FromClauseContext fromClause() throws RecognitionException {
		FromClauseContext _localctx = new FromClauseContext(_ctx, getState());
		enterRule(_localctx, 12, RULE_fromClause);
		int _la;
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(106);
			tableRef();
			setState(111);
			_errHandler.sync(this);
			_la = _input.LA(1);
			while (_la==COMMA) {
				{
				{
				setState(107);
				match(COMMA);
				setState(108);
				tableRef();
				}
				}
				setState(113);
				_errHandler.sync(this);
				_la = _input.LA(1);
			}
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class TableRefContext extends ParserRuleContext {
		public List<TerminalNode> ID() { return getTokens(OracleSQLParser.ID); }
		public TerminalNode ID(int i) {
			return getToken(OracleSQLParser.ID, i);
		}
		public List<TerminalNode> DOT() { return getTokens(OracleSQLParser.DOT); }
		public TerminalNode DOT(int i) {
			return getToken(OracleSQLParser.DOT, i);
		}
		public AliasContext alias() {
			return getRuleContext(AliasContext.class,0);
		}
		public WhereClauseContext whereClause() {
			return getRuleContext(WhereClauseContext.class,0);
		}
		public TableRefContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_tableRef; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterTableRef(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitTableRef(this);
		}
	}

	public final TableRefContext tableRef() throws RecognitionException {
		TableRefContext _localctx = new TableRefContext(_ctx, getState());
		enterRule(_localctx, 14, RULE_tableRef);
		int _la;
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(114);
			match(ID);
			setState(119);
			_errHandler.sync(this);
			_la = _input.LA(1);
			while (_la==DOT) {
				{
				{
				setState(115);
				match(DOT);
				setState(116);
				match(ID);
				}
				}
				setState(121);
				_errHandler.sync(this);
				_la = _input.LA(1);
			}
			setState(123);
			_errHandler.sync(this);
			switch ( getInterpreter().adaptivePredict(_input,9,_ctx) ) {
			case 1:
				{
				setState(122);
				alias();
				}
				break;
			}
			setState(126);
			_errHandler.sync(this);
			switch ( getInterpreter().adaptivePredict(_input,10,_ctx) ) {
			case 1:
				{
				setState(125);
				whereClause();
				}
				break;
			}
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class AliasContext extends ParserRuleContext {
		public TerminalNode AS() { return getToken(OracleSQLParser.AS, 0); }
		public TerminalNode ID() { return getToken(OracleSQLParser.ID, 0); }
		public AliasContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_alias; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterAlias(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitAlias(this);
		}
	}

	public final AliasContext alias() throws RecognitionException {
		AliasContext _localctx = new AliasContext(_ctx, getState());
		enterRule(_localctx, 16, RULE_alias);
		try {
			setState(131);
			_errHandler.sync(this);
			switch (_input.LA(1)) {
			case AS:
				enterOuterAlt(_localctx, 1);
				{
				setState(128);
				match(AS);
				setState(129);
				match(ID);
				}
				break;
			case ID:
				enterOuterAlt(_localctx, 2);
				{
				setState(130);
				match(ID);
				}
				break;
			default:
				throw new NoViableAltException(this);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class WhereClauseContext extends ParserRuleContext {
		public List<WherePredicateContext> wherePredicate() {
			return getRuleContexts(WherePredicateContext.class);
		}
		public WherePredicateContext wherePredicate(int i) {
			return getRuleContext(WherePredicateContext.class,i);
		}
		public List<TerminalNode> AND() { return getTokens(OracleSQLParser.AND); }
		public TerminalNode AND(int i) {
			return getToken(OracleSQLParser.AND, i);
		}
		public WhereClauseContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_whereClause; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterWhereClause(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitWhereClause(this);
		}
	}

	public final WhereClauseContext whereClause() throws RecognitionException {
		WhereClauseContext _localctx = new WhereClauseContext(_ctx, getState());
		enterRule(_localctx, 18, RULE_whereClause);
		int _la;
		try {
			int _alt;
			enterOuterAlt(_localctx, 1);
			{
			setState(134);
			_errHandler.sync(this);
			_la = _input.LA(1);
			if (_la==AND) {
				{
				setState(133);
				match(AND);
				}
			}

			setState(136);
			wherePredicate();
			setState(141);
			_errHandler.sync(this);
			_alt = getInterpreter().adaptivePredict(_input,13,_ctx);
			while ( _alt!=2 && _alt!=org.antlr.v4.runtime.atn.ATN.INVALID_ALT_NUMBER ) {
				if ( _alt==1 ) {
					{
					{
					setState(137);
					match(AND);
					setState(138);
					wherePredicate();
					}
					} 
				}
				setState(143);
				_errHandler.sync(this);
				_alt = getInterpreter().adaptivePredict(_input,13,_ctx);
			}
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class WherePredicateContext extends ParserRuleContext {
		public ConditionExprContext conditionExpr() {
			return getRuleContext(ConditionExprContext.class,0);
		}
		public WherePredicateContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_wherePredicate; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterWherePredicate(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitWherePredicate(this);
		}
	}

	public final WherePredicateContext wherePredicate() throws RecognitionException {
		WherePredicateContext _localctx = new WherePredicateContext(_ctx, getState());
		enterRule(_localctx, 20, RULE_wherePredicate);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(144);
			conditionExpr(0);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class ConditionExprContext extends ParserRuleContext {
		public PrimaryContext primary() {
			return getRuleContext(PrimaryContext.class,0);
		}
		public List<ConditionExprContext> conditionExpr() {
			return getRuleContexts(ConditionExprContext.class);
		}
		public ConditionExprContext conditionExpr(int i) {
			return getRuleContext(ConditionExprContext.class,i);
		}
		public TerminalNode AND() { return getToken(OracleSQLParser.AND, 0); }
		public TerminalNode OR() { return getToken(OracleSQLParser.OR, 0); }
		public ConditionExprContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_conditionExpr; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterConditionExpr(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitConditionExpr(this);
		}
	}

	public final ConditionExprContext conditionExpr() throws RecognitionException {
		return conditionExpr(0);
	}

	private ConditionExprContext conditionExpr(int _p) throws RecognitionException {
		ParserRuleContext _parentctx = _ctx;
		int _parentState = getState();
		ConditionExprContext _localctx = new ConditionExprContext(_ctx, _parentState);
		ConditionExprContext _prevctx = _localctx;
		int _startState = 22;
		enterRecursionRule(_localctx, 22, RULE_conditionExpr, _p);
		try {
			int _alt;
			enterOuterAlt(_localctx, 1);
			{
			{
			setState(147);
			primary();
			}
			_ctx.stop = _input.LT(-1);
			setState(157);
			_errHandler.sync(this);
			_alt = getInterpreter().adaptivePredict(_input,15,_ctx);
			while ( _alt!=2 && _alt!=org.antlr.v4.runtime.atn.ATN.INVALID_ALT_NUMBER ) {
				if ( _alt==1 ) {
					if ( _parseListeners!=null ) triggerExitRuleEvent();
					_prevctx = _localctx;
					{
					setState(155);
					_errHandler.sync(this);
					switch ( getInterpreter().adaptivePredict(_input,14,_ctx) ) {
					case 1:
						{
						_localctx = new ConditionExprContext(_parentctx, _parentState);
						pushNewRecursionContext(_localctx, _startState, RULE_conditionExpr);
						setState(149);
						if (!(precpred(_ctx, 3))) throw new FailedPredicateException(this, "precpred(_ctx, 3)");
						setState(150);
						match(AND);
						setState(151);
						conditionExpr(4);
						}
						break;
					case 2:
						{
						_localctx = new ConditionExprContext(_parentctx, _parentState);
						pushNewRecursionContext(_localctx, _startState, RULE_conditionExpr);
						setState(152);
						if (!(precpred(_ctx, 2))) throw new FailedPredicateException(this, "precpred(_ctx, 2)");
						setState(153);
						match(OR);
						setState(154);
						conditionExpr(3);
						}
						break;
					}
					} 
				}
				setState(159);
				_errHandler.sync(this);
				_alt = getInterpreter().adaptivePredict(_input,15,_ctx);
			}
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			unrollRecursionContexts(_parentctx);
		}
		return _localctx;
	}

	public static class OrderByListContext extends ParserRuleContext {
		public TerminalNode ORDER() { return getToken(OracleSQLParser.ORDER, 0); }
		public TerminalNode BY() { return getToken(OracleSQLParser.BY, 0); }
		public List<OrderByItemContext> orderByItem() {
			return getRuleContexts(OrderByItemContext.class);
		}
		public OrderByItemContext orderByItem(int i) {
			return getRuleContext(OrderByItemContext.class,i);
		}
		public List<TerminalNode> COMMA() { return getTokens(OracleSQLParser.COMMA); }
		public TerminalNode COMMA(int i) {
			return getToken(OracleSQLParser.COMMA, i);
		}
		public OrderByListContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_orderByList; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterOrderByList(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitOrderByList(this);
		}
	}

	public final OrderByListContext orderByList() throws RecognitionException {
		OrderByListContext _localctx = new OrderByListContext(_ctx, getState());
		enterRule(_localctx, 24, RULE_orderByList);
		int _la;
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(160);
			match(ORDER);
			setState(161);
			match(BY);
			setState(162);
			orderByItem();
			setState(167);
			_errHandler.sync(this);
			_la = _input.LA(1);
			while (_la==COMMA) {
				{
				{
				setState(163);
				match(COMMA);
				setState(164);
				orderByItem();
				}
				}
				setState(169);
				_errHandler.sync(this);
				_la = _input.LA(1);
			}
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class OrderByItemContext extends ParserRuleContext {
		public ExprContext expr() {
			return getRuleContext(ExprContext.class,0);
		}
		public TerminalNode ASC() { return getToken(OracleSQLParser.ASC, 0); }
		public TerminalNode DESC() { return getToken(OracleSQLParser.DESC, 0); }
		public OrderByItemContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_orderByItem; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterOrderByItem(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitOrderByItem(this);
		}
	}

	public final OrderByItemContext orderByItem() throws RecognitionException {
		OrderByItemContext _localctx = new OrderByItemContext(_ctx, getState());
		enterRule(_localctx, 26, RULE_orderByItem);
		int _la;
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(170);
			expr();
			setState(172);
			_errHandler.sync(this);
			_la = _input.LA(1);
			if (_la==ASC || _la==DESC) {
				{
				setState(171);
				_la = _input.LA(1);
				if ( !(_la==ASC || _la==DESC) ) {
				_errHandler.recoverInline(this);
				}
				else {
					if ( _input.LA(1)==Token.EOF ) matchedEOF = true;
					_errHandler.reportMatch(this);
					consume();
				}
				}
			}

			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class LimitClauseContext extends ParserRuleContext {
		public TerminalNode LIMIT() { return getToken(OracleSQLParser.LIMIT, 0); }
		public IntegerContext integer() {
			return getRuleContext(IntegerContext.class,0);
		}
		public LimitClauseContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_limitClause; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterLimitClause(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitLimitClause(this);
		}
	}

	public final LimitClauseContext limitClause() throws RecognitionException {
		LimitClauseContext _localctx = new LimitClauseContext(_ctx, getState());
		enterRule(_localctx, 28, RULE_limitClause);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(174);
			match(LIMIT);
			setState(175);
			integer();
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class FetchClauseContext extends ParserRuleContext {
		public TerminalNode FETCH() { return getToken(OracleSQLParser.FETCH, 0); }
		public TerminalNode FIRST() { return getToken(OracleSQLParser.FIRST, 0); }
		public IntegerContext integer() {
			return getRuleContext(IntegerContext.class,0);
		}
		public TerminalNode ROWS() { return getToken(OracleSQLParser.ROWS, 0); }
		public TerminalNode ONLY() { return getToken(OracleSQLParser.ONLY, 0); }
		public FetchClauseContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_fetchClause; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterFetchClause(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitFetchClause(this);
		}
	}

	public final FetchClauseContext fetchClause() throws RecognitionException {
		FetchClauseContext _localctx = new FetchClauseContext(_ctx, getState());
		enterRule(_localctx, 30, RULE_fetchClause);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(177);
			match(FETCH);
			setState(178);
			match(FIRST);
			setState(179);
			integer();
			setState(180);
			match(ROWS);
			setState(181);
			match(ONLY);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class IntegerContext extends ParserRuleContext {
		public TerminalNode INTEGER() { return getToken(OracleSQLParser.INTEGER, 0); }
		public IntegerContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_integer; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterInteger(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitInteger(this);
		}
	}

	public final IntegerContext integer() throws RecognitionException {
		IntegerContext _localctx = new IntegerContext(_ctx, getState());
		enterRule(_localctx, 32, RULE_integer);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(183);
			match(INTEGER);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class PrimaryContext extends ParserRuleContext {
		public List<TerminalNode> ID() { return getTokens(OracleSQLParser.ID); }
		public TerminalNode ID(int i) {
			return getToken(OracleSQLParser.ID, i);
		}
		public List<TerminalNode> DOT() { return getTokens(OracleSQLParser.DOT); }
		public TerminalNode DOT(int i) {
			return getToken(OracleSQLParser.DOT, i);
		}
		public TerminalNode INTEGER() { return getToken(OracleSQLParser.INTEGER, 0); }
		public TerminalNode FLOAT_VAL() { return getToken(OracleSQLParser.FLOAT_VAL, 0); }
		public TerminalNode DIGITS() { return getToken(OracleSQLParser.DIGITS, 0); }
		public TerminalNode STRING() { return getToken(OracleSQLParser.STRING, 0); }
		public TerminalNode TRUE() { return getToken(OracleSQLParser.TRUE, 0); }
		public TerminalNode FALSE() { return getToken(OracleSQLParser.FALSE, 0); }
		public TerminalNode SYSDATE() { return getToken(OracleSQLParser.SYSDATE, 0); }
		public TerminalNode CURRENT_DATE() { return getToken(OracleSQLParser.CURRENT_DATE, 0); }
		public TerminalNode CURRENT_TIMESTAMP() { return getToken(OracleSQLParser.CURRENT_TIMESTAMP, 0); }
		public TerminalNode ROWNUM() { return getToken(OracleSQLParser.ROWNUM, 0); }
		public TerminalNode NULL() { return getToken(OracleSQLParser.NULL, 0); }
		public TerminalNode QUESTION() { return getToken(OracleSQLParser.QUESTION, 0); }
		public TerminalNode COLON() { return getToken(OracleSQLParser.COLON, 0); }
		public PrimaryContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_primary; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterPrimary(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitPrimary(this);
		}
	}

	public final PrimaryContext primary() throws RecognitionException {
		PrimaryContext _localctx = new PrimaryContext(_ctx, getState());
		enterRule(_localctx, 34, RULE_primary);
		try {
			int _alt;
			setState(207);
			_errHandler.sync(this);
			switch (_input.LA(1)) {
			case ID:
				enterOuterAlt(_localctx, 1);
				{
				setState(185);
				match(ID);
				setState(190);
				_errHandler.sync(this);
				_alt = getInterpreter().adaptivePredict(_input,18,_ctx);
				while ( _alt!=2 && _alt!=org.antlr.v4.runtime.atn.ATN.INVALID_ALT_NUMBER ) {
					if ( _alt==1 ) {
						{
						{
						setState(186);
						match(DOT);
						setState(187);
						match(ID);
						}
						} 
					}
					setState(192);
					_errHandler.sync(this);
					_alt = getInterpreter().adaptivePredict(_input,18,_ctx);
				}
				}
				break;
			case INTEGER:
				enterOuterAlt(_localctx, 2);
				{
				setState(193);
				match(INTEGER);
				}
				break;
			case FLOAT_VAL:
				enterOuterAlt(_localctx, 3);
				{
				setState(194);
				match(FLOAT_VAL);
				}
				break;
			case DIGITS:
				enterOuterAlt(_localctx, 4);
				{
				setState(195);
				match(DIGITS);
				}
				break;
			case STRING:
				enterOuterAlt(_localctx, 5);
				{
				setState(196);
				match(STRING);
				}
				break;
			case TRUE:
				enterOuterAlt(_localctx, 6);
				{
				setState(197);
				match(TRUE);
				}
				break;
			case FALSE:
				enterOuterAlt(_localctx, 7);
				{
				setState(198);
				match(FALSE);
				}
				break;
			case SYSDATE:
				enterOuterAlt(_localctx, 8);
				{
				setState(199);
				match(SYSDATE);
				}
				break;
			case CURRENT_DATE:
				enterOuterAlt(_localctx, 9);
				{
				setState(200);
				match(CURRENT_DATE);
				}
				break;
			case CURRENT_TIMESTAMP:
				enterOuterAlt(_localctx, 10);
				{
				setState(201);
				match(CURRENT_TIMESTAMP);
				}
				break;
			case ROWNUM:
				enterOuterAlt(_localctx, 11);
				{
				setState(202);
				match(ROWNUM);
				}
				break;
			case NULL:
				enterOuterAlt(_localctx, 12);
				{
				setState(203);
				match(NULL);
				}
				break;
			case QUESTION:
				enterOuterAlt(_localctx, 13);
				{
				setState(204);
				match(QUESTION);
				}
				break;
			case COLON:
				enterOuterAlt(_localctx, 14);
				{
				setState(205);
				match(COLON);
				setState(206);
				match(ID);
				}
				break;
			default:
				throw new NoViableAltException(this);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class ExprContext extends ParserRuleContext {
		public PrimaryContext primary() {
			return getRuleContext(PrimaryContext.class,0);
		}
		public OpExprSuffixContext opExprSuffix() {
			return getRuleContext(OpExprSuffixContext.class,0);
		}
		public ExprContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_expr; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterExpr(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitExpr(this);
		}
	}

	public final ExprContext expr() throws RecognitionException {
		ExprContext _localctx = new ExprContext(_ctx, getState());
		enterRule(_localctx, 36, RULE_expr);
		try {
			setState(213);
			_errHandler.sync(this);
			switch ( getInterpreter().adaptivePredict(_input,20,_ctx) ) {
			case 1:
				enterOuterAlt(_localctx, 1);
				{
				setState(209);
				primary();
				}
				break;
			case 2:
				enterOuterAlt(_localctx, 2);
				{
				setState(210);
				primary();
				setState(211);
				opExprSuffix();
				}
				break;
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class OpExprSuffixContext extends ParserRuleContext {
		public TerminalNode EQ() { return getToken(OracleSQLParser.EQ, 0); }
		public PrimaryContext primary() {
			return getRuleContext(PrimaryContext.class,0);
		}
		public TerminalNode NEQ() { return getToken(OracleSQLParser.NEQ, 0); }
		public TerminalNode LT() { return getToken(OracleSQLParser.LT, 0); }
		public TerminalNode GT() { return getToken(OracleSQLParser.GT, 0); }
		public TerminalNode LTE() { return getToken(OracleSQLParser.LTE, 0); }
		public TerminalNode GTE() { return getToken(OracleSQLParser.GTE, 0); }
		public TerminalNode PLUS() { return getToken(OracleSQLParser.PLUS, 0); }
		public TerminalNode MINUS() { return getToken(OracleSQLParser.MINUS, 0); }
		public TerminalNode STAR() { return getToken(OracleSQLParser.STAR, 0); }
		public TerminalNode SLASH() { return getToken(OracleSQLParser.SLASH, 0); }
		public TerminalNode CONCAT() { return getToken(OracleSQLParser.CONCAT, 0); }
		public OpExprSuffixContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_opExprSuffix; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterOpExprSuffix(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitOpExprSuffix(this);
		}
	}

	public final OpExprSuffixContext opExprSuffix() throws RecognitionException {
		OpExprSuffixContext _localctx = new OpExprSuffixContext(_ctx, getState());
		enterRule(_localctx, 38, RULE_opExprSuffix);
		try {
			setState(237);
			_errHandler.sync(this);
			switch (_input.LA(1)) {
			case EQ:
				enterOuterAlt(_localctx, 1);
				{
				setState(215);
				match(EQ);
				setState(216);
				primary();
				}
				break;
			case NEQ:
				enterOuterAlt(_localctx, 2);
				{
				setState(217);
				match(NEQ);
				setState(218);
				primary();
				}
				break;
			case LT:
				enterOuterAlt(_localctx, 3);
				{
				setState(219);
				match(LT);
				setState(220);
				primary();
				}
				break;
			case GT:
				enterOuterAlt(_localctx, 4);
				{
				setState(221);
				match(GT);
				setState(222);
				primary();
				}
				break;
			case LTE:
				enterOuterAlt(_localctx, 5);
				{
				setState(223);
				match(LTE);
				setState(224);
				primary();
				}
				break;
			case GTE:
				enterOuterAlt(_localctx, 6);
				{
				setState(225);
				match(GTE);
				setState(226);
				primary();
				}
				break;
			case PLUS:
				enterOuterAlt(_localctx, 7);
				{
				setState(227);
				match(PLUS);
				setState(228);
				primary();
				}
				break;
			case MINUS:
				enterOuterAlt(_localctx, 8);
				{
				setState(229);
				match(MINUS);
				setState(230);
				primary();
				}
				break;
			case STAR:
				enterOuterAlt(_localctx, 9);
				{
				setState(231);
				match(STAR);
				setState(232);
				primary();
				}
				break;
			case SLASH:
				enterOuterAlt(_localctx, 10);
				{
				setState(233);
				match(SLASH);
				setState(234);
				primary();
				}
				break;
			case CONCAT:
				enterOuterAlt(_localctx, 11);
				{
				setState(235);
				match(CONCAT);
				setState(236);
				primary();
				}
				break;
			default:
				throw new NoViableAltException(this);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class NumberLiteralContext extends ParserRuleContext {
		public TerminalNode DIGITS() { return getToken(OracleSQLParser.DIGITS, 0); }
		public TerminalNode FLOAT_VAL() { return getToken(OracleSQLParser.FLOAT_VAL, 0); }
		public TerminalNode HEX_NUM() { return getToken(OracleSQLParser.HEX_NUM, 0); }
		public NumberLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_numberLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterNumberLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitNumberLiteral(this);
		}
	}

	public final NumberLiteralContext numberLiteral() throws RecognitionException {
		NumberLiteralContext _localctx = new NumberLiteralContext(_ctx, getState());
		enterRule(_localctx, 40, RULE_numberLiteral);
		int _la;
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(239);
			_la = _input.LA(1);
			if ( !((((_la) & ~0x3f) == 0 && ((1L << _la) & ((1L << DIGITS) | (1L << FLOAT_VAL) | (1L << HEX_NUM))) != 0)) ) {
			_errHandler.recoverInline(this);
			}
			else {
				if ( _input.LA(1)==Token.EOF ) matchedEOF = true;
				_errHandler.reportMatch(this);
				consume();
			}
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class FloatLiteralContext extends ParserRuleContext {
		public TerminalNode FLOAT_VAL() { return getToken(OracleSQLParser.FLOAT_VAL, 0); }
		public FloatLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_floatLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterFloatLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitFloatLiteral(this);
		}
	}

	public final FloatLiteralContext floatLiteral() throws RecognitionException {
		FloatLiteralContext _localctx = new FloatLiteralContext(_ctx, getState());
		enterRule(_localctx, 42, RULE_floatLiteral);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(241);
			match(FLOAT_VAL);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class StringLiteralContext extends ParserRuleContext {
		public TerminalNode STR() { return getToken(OracleSQLParser.STR, 0); }
		public StringLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_stringLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterStringLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitStringLiteral(this);
		}
	}

	public final StringLiteralContext stringLiteral() throws RecognitionException {
		StringLiteralContext _localctx = new StringLiteralContext(_ctx, getState());
		enterRule(_localctx, 44, RULE_stringLiteral);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(243);
			match(STR);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class TrueLiteralContext extends ParserRuleContext {
		public TerminalNode TRUE() { return getToken(OracleSQLParser.TRUE, 0); }
		public TrueLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_trueLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterTrueLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitTrueLiteral(this);
		}
	}

	public final TrueLiteralContext trueLiteral() throws RecognitionException {
		TrueLiteralContext _localctx = new TrueLiteralContext(_ctx, getState());
		enterRule(_localctx, 46, RULE_trueLiteral);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(245);
			match(TRUE);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class FalseLiteralContext extends ParserRuleContext {
		public TerminalNode FALSE() { return getToken(OracleSQLParser.FALSE, 0); }
		public FalseLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_falseLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterFalseLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitFalseLiteral(this);
		}
	}

	public final FalseLiteralContext falseLiteral() throws RecognitionException {
		FalseLiteralContext _localctx = new FalseLiteralContext(_ctx, getState());
		enterRule(_localctx, 48, RULE_falseLiteral);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(247);
			match(FALSE);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class SysdateLiteralContext extends ParserRuleContext {
		public TerminalNode SYSDATE() { return getToken(OracleSQLParser.SYSDATE, 0); }
		public SysdateLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_sysdateLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterSysdateLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitSysdateLiteral(this);
		}
	}

	public final SysdateLiteralContext sysdateLiteral() throws RecognitionException {
		SysdateLiteralContext _localctx = new SysdateLiteralContext(_ctx, getState());
		enterRule(_localctx, 50, RULE_sysdateLiteral);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(249);
			match(SYSDATE);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class CurrentDateLiteralContext extends ParserRuleContext {
		public TerminalNode CURRENT_DATE() { return getToken(OracleSQLParser.CURRENT_DATE, 0); }
		public CurrentDateLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_currentDateLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterCurrentDateLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitCurrentDateLiteral(this);
		}
	}

	public final CurrentDateLiteralContext currentDateLiteral() throws RecognitionException {
		CurrentDateLiteralContext _localctx = new CurrentDateLiteralContext(_ctx, getState());
		enterRule(_localctx, 52, RULE_currentDateLiteral);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(251);
			match(CURRENT_DATE);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class CurrentTimestampLiteralContext extends ParserRuleContext {
		public TerminalNode CURRENT_TIMESTAMP() { return getToken(OracleSQLParser.CURRENT_TIMESTAMP, 0); }
		public CurrentTimestampLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_currentTimestampLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterCurrentTimestampLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitCurrentTimestampLiteral(this);
		}
	}

	public final CurrentTimestampLiteralContext currentTimestampLiteral() throws RecognitionException {
		CurrentTimestampLiteralContext _localctx = new CurrentTimestampLiteralContext(_ctx, getState());
		enterRule(_localctx, 54, RULE_currentTimestampLiteral);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(253);
			match(CURRENT_TIMESTAMP);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class RownumLiteralContext extends ParserRuleContext {
		public TerminalNode ROWNUM() { return getToken(OracleSQLParser.ROWNUM, 0); }
		public RownumLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_rownumLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterRownumLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitRownumLiteral(this);
		}
	}

	public final RownumLiteralContext rownumLiteral() throws RecognitionException {
		RownumLiteralContext _localctx = new RownumLiteralContext(_ctx, getState());
		enterRule(_localctx, 56, RULE_rownumLiteral);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(255);
			match(ROWNUM);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class NullLiteralContext extends ParserRuleContext {
		public TerminalNode NULL() { return getToken(OracleSQLParser.NULL, 0); }
		public NullLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_nullLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterNullLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitNullLiteral(this);
		}
	}

	public final NullLiteralContext nullLiteral() throws RecognitionException {
		NullLiteralContext _localctx = new NullLiteralContext(_ctx, getState());
		enterRule(_localctx, 58, RULE_nullLiteral);
		try {
			enterOuterAlt(_localctx, 1);
			{
			setState(257);
			match(NULL);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public static class BindLiteralContext extends ParserRuleContext {
		public TerminalNode QUESTION() { return getToken(OracleSQLParser.QUESTION, 0); }
		public TerminalNode COLON() { return getToken(OracleSQLParser.COLON, 0); }
		public TerminalNode ID() { return getToken(OracleSQLParser.ID, 0); }
		public BindLiteralContext(ParserRuleContext parent, int invokingState) {
			super(parent, invokingState);
		}
		@Override public int getRuleIndex() { return RULE_bindLiteral; }
		@Override
		public void enterRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).enterBindLiteral(this);
		}
		@Override
		public void exitRule(ParseTreeListener listener) {
			if ( listener instanceof OracleSQLListener ) ((OracleSQLListener)listener).exitBindLiteral(this);
		}
	}

	public final BindLiteralContext bindLiteral() throws RecognitionException {
		BindLiteralContext _localctx = new BindLiteralContext(_ctx, getState());
		enterRule(_localctx, 60, RULE_bindLiteral);
		try {
			setState(262);
			_errHandler.sync(this);
			switch (_input.LA(1)) {
			case QUESTION:
				enterOuterAlt(_localctx, 1);
				{
				setState(259);
				match(QUESTION);
				}
				break;
			case COLON:
				enterOuterAlt(_localctx, 2);
				{
				setState(260);
				match(COLON);
				setState(261);
				match(ID);
				}
				break;
			default:
				throw new NoViableAltException(this);
			}
		}
		catch (RecognitionException re) {
			_localctx.exception = re;
			_errHandler.reportError(this, re);
			_errHandler.recover(this, re);
		}
		finally {
			exitRule();
		}
		return _localctx;
	}

	public boolean sempred(RuleContext _localctx, int ruleIndex, int predIndex) {
		switch (ruleIndex) {
		case 11:
			return conditionExpr_sempred((ConditionExprContext)_localctx, predIndex);
		}
		return true;
	}
	private boolean conditionExpr_sempred(ConditionExprContext _localctx, int predIndex) {
		switch (predIndex) {
		case 0:
			return precpred(_ctx, 3);
		case 1:
			return precpred(_ctx, 2);
		}
		return true;
	}

	public static final String _serializedATN =
		"\3\u608b\ua72a\u8133\ub9ed\u417c\u3be7\u7786\u5964\3{\u010b\4\2\t\2\4"+
		"\3\t\3\4\4\t\4\4\5\t\5\4\6\t\6\4\7\t\7\4\b\t\b\4\t\t\t\4\n\t\n\4\13\t"+
		"\13\4\f\t\f\4\r\t\r\4\16\t\16\4\17\t\17\4\20\t\20\4\21\t\21\4\22\t\22"+
		"\4\23\t\23\4\24\t\24\4\25\t\25\4\26\t\26\4\27\t\27\4\30\t\30\4\31\t\31"+
		"\4\32\t\32\4\33\t\33\4\34\t\34\4\35\t\35\4\36\t\36\4\37\t\37\4 \t \3\2"+
		"\3\2\3\2\5\2D\n\2\3\3\3\3\3\4\3\4\3\5\3\5\3\5\3\5\3\5\5\5O\n\5\3\5\5\5"+
		"R\n\5\3\5\3\5\5\5V\n\5\3\6\3\6\3\6\7\6[\n\6\f\6\16\6^\13\6\5\6`\n\6\3"+
		"\7\3\7\3\7\3\7\3\7\3\7\3\7\3\7\3\7\5\7k\n\7\3\b\3\b\3\b\7\bp\n\b\f\b\16"+
		"\bs\13\b\3\t\3\t\3\t\7\tx\n\t\f\t\16\t{\13\t\3\t\5\t~\n\t\3\t\5\t\u0081"+
		"\n\t\3\n\3\n\3\n\5\n\u0086\n\n\3\13\5\13\u0089\n\13\3\13\3\13\3\13\7\13"+
		"\u008e\n\13\f\13\16\13\u0091\13\13\3\f\3\f\3\r\3\r\3\r\3\r\3\r\3\r\3\r"+
		"\3\r\3\r\7\r\u009e\n\r\f\r\16\r\u00a1\13\r\3\16\3\16\3\16\3\16\3\16\7"+
		"\16\u00a8\n\16\f\16\16\16\u00ab\13\16\3\17\3\17\5\17\u00af\n\17\3\20\3"+
		"\20\3\20\3\21\3\21\3\21\3\21\3\21\3\21\3\22\3\22\3\23\3\23\3\23\7\23\u00bf"+
		"\n\23\f\23\16\23\u00c2\13\23\3\23\3\23\3\23\3\23\3\23\3\23\3\23\3\23\3"+
		"\23\3\23\3\23\3\23\3\23\3\23\5\23\u00d2\n\23\3\24\3\24\3\24\3\24\5\24"+
		"\u00d8\n\24\3\25\3\25\3\25\3\25\3\25\3\25\3\25\3\25\3\25\3\25\3\25\3\25"+
		"\3\25\3\25\3\25\3\25\3\25\3\25\3\25\3\25\3\25\3\25\5\25\u00f0\n\25\3\26"+
		"\3\26\3\27\3\27\3\30\3\30\3\31\3\31\3\32\3\32\3\33\3\33\3\34\3\34\3\35"+
		"\3\35\3\36\3\36\3\37\3\37\3 \3 \3 \5 \u0109\n \3 \2\3\30!\2\4\6\b\n\f"+
		"\16\20\22\24\26\30\32\34\36 \"$&(*,.\60\62\64\668:<>\2\4\3\2rs\4\2\4\5"+
		"\7\7\2\u011b\2C\3\2\2\2\4E\3\2\2\2\6G\3\2\2\2\bI\3\2\2\2\n_\3\2\2\2\f"+
		"j\3\2\2\2\16l\3\2\2\2\20t\3\2\2\2\22\u0085\3\2\2\2\24\u0088\3\2\2\2\26"+
		"\u0092\3\2\2\2\30\u0094\3\2\2\2\32\u00a2\3\2\2\2\34\u00ac\3\2\2\2\36\u00b0"+
		"\3\2\2\2 \u00b3\3\2\2\2\"\u00b9\3\2\2\2$\u00d1\3\2\2\2&\u00d7\3\2\2\2"+
		"(\u00ef\3\2\2\2*\u00f1\3\2\2\2,\u00f3\3\2\2\2.\u00f5\3\2\2\2\60\u00f7"+
		"\3\2\2\2\62\u00f9\3\2\2\2\64\u00fb\3\2\2\2\66\u00fd\3\2\2\28\u00ff\3\2"+
		"\2\2:\u0101\3\2\2\2<\u0103\3\2\2\2>\u0108\3\2\2\2@D\5\b\5\2AD\5\4\3\2"+
		"BD\5\6\4\2C@\3\2\2\2CA\3\2\2\2CB\3\2\2\2D\3\3\2\2\2EF\7c\2\2F\5\3\2\2"+
		"\2GH\7d\2\2H\7\3\2\2\2IJ\7\33\2\2JK\5\n\6\2KL\7\34\2\2LN\5\16\b\2MO\5"+
		"\24\13\2NM\3\2\2\2NO\3\2\2\2OQ\3\2\2\2PR\5\32\16\2QP\3\2\2\2QR\3\2\2\2"+
		"RU\3\2\2\2SV\5\36\20\2TV\5 \21\2US\3\2\2\2UT\3\2\2\2UV\3\2\2\2V\t\3\2"+
		"\2\2W\\\5\f\7\2XY\7\26\2\2Y[\5\f\7\2ZX\3\2\2\2[^\3\2\2\2\\Z\3\2\2\2\\"+
		"]\3\2\2\2]`\3\2\2\2^\\\3\2\2\2_W\3\2\2\2_`\3\2\2\2`\13\3\2\2\2ak\7\n\2"+
		"\2bc\5&\24\2cd\7x\2\2de\7v\2\2ek\3\2\2\2fk\5&\24\2gh\7v\2\2hi\7\27\2\2"+
		"ik\7\n\2\2ja\3\2\2\2jb\3\2\2\2jf\3\2\2\2jg\3\2\2\2k\r\3\2\2\2lq\5\20\t"+
		"\2mn\7\26\2\2np\5\20\t\2om\3\2\2\2ps\3\2\2\2qo\3\2\2\2qr\3\2\2\2r\17\3"+
		"\2\2\2sq\3\2\2\2ty\7v\2\2uv\7\27\2\2vx\7v\2\2wu\3\2\2\2x{\3\2\2\2yw\3"+
		"\2\2\2yz\3\2\2\2z}\3\2\2\2{y\3\2\2\2|~\5\22\n\2}|\3\2\2\2}~\3\2\2\2~\u0080"+
		"\3\2\2\2\177\u0081\5\24\13\2\u0080\177\3\2\2\2\u0080\u0081\3\2\2\2\u0081"+
		"\21\3\2\2\2\u0082\u0083\7x\2\2\u0083\u0086\7v\2\2\u0084\u0086\7v\2\2\u0085"+
		"\u0082\3\2\2\2\u0085\u0084\3\2\2\2\u0086\23\3\2\2\2\u0087\u0089\7w\2\2"+
		"\u0088\u0087\3\2\2\2\u0088\u0089\3\2\2\2\u0089\u008a\3\2\2\2\u008a\u008f"+
		"\5\26\f\2\u008b\u008c\7w\2\2\u008c\u008e\5\26\f\2\u008d\u008b\3\2\2\2"+
		"\u008e\u0091\3\2\2\2\u008f\u008d\3\2\2\2\u008f\u0090\3\2\2\2\u0090\25"+
		"\3\2\2\2\u0091\u008f\3\2\2\2\u0092\u0093\5\30\r\2\u0093\27\3\2\2\2\u0094"+
		"\u0095\b\r\1\2\u0095\u0096\5$\23\2\u0096\u009f\3\2\2\2\u0097\u0098\f\5"+
		"\2\2\u0098\u0099\7w\2\2\u0099\u009e\5\30\r\6\u009a\u009b\f\4\2\2\u009b"+
		"\u009c\7\16\2\2\u009c\u009e\5\30\r\5\u009d\u0097\3\2\2\2\u009d\u009a\3"+
		"\2\2\2\u009e\u00a1\3\2\2\2\u009f\u009d\3\2\2\2\u009f\u00a0\3\2\2\2\u00a0"+
		"\31\3\2\2\2\u00a1\u009f\3\2\2\2\u00a2\u00a3\7u\2\2\u00a3\u00a4\7y\2\2"+
		"\u00a4\u00a9\5\34\17\2\u00a5\u00a6\7\26\2\2\u00a6\u00a8\5\34\17\2\u00a7"+
		"\u00a5\3\2\2\2\u00a8\u00ab\3\2\2\2\u00a9\u00a7\3\2\2\2\u00a9\u00aa\3\2"+
		"\2\2\u00aa\33\3\2\2\2\u00ab\u00a9\3\2\2\2\u00ac\u00ae\5&\24\2\u00ad\u00af"+
		"\t\2\2\2\u00ae\u00ad\3\2\2\2\u00ae\u00af\3\2\2\2\u00af\35\3\2\2\2\u00b0"+
		"\u00b1\7t\2\2\u00b1\u00b2\5\"\22\2\u00b2\37\3\2\2\2\u00b3\u00b4\7l\2\2"+
		"\u00b4\u00b5\7k\2\2\u00b5\u00b6\5\"\22\2\u00b6\u00b7\7m\2\2\u00b7\u00b8"+
		"\7n\2\2\u00b8!\3\2\2\2\u00b9\u00ba\7\64\2\2\u00ba#\3\2\2\2\u00bb\u00c0"+
		"\7v\2\2\u00bc\u00bd\7\27\2\2\u00bd\u00bf\7v\2\2\u00be\u00bc\3\2\2\2\u00bf"+
		"\u00c2\3\2\2\2\u00c0\u00be\3\2\2\2\u00c0\u00c1\3\2\2\2\u00c1\u00d2\3\2"+
		"\2\2\u00c2\u00c0\3\2\2\2\u00c3\u00d2\7\64\2\2\u00c4\u00d2\7\5\2\2\u00c5"+
		"\u00d2\7\4\2\2\u00c6\u00d2\7<\2\2\u00c7\u00d2\7o\2\2\u00c8\u00d2\7p\2"+
		"\2\u00c9\u00d2\7J\2\2\u00ca\u00d2\7P\2\2\u00cb\u00d2\7Q\2\2\u00cc\u00d2"+
		"\7I\2\2\u00cd\u00d2\7q\2\2\u00ce\u00d2\7\32\2\2\u00cf\u00d0\7\31\2\2\u00d0"+
		"\u00d2\7v\2\2\u00d1\u00bb\3\2\2\2\u00d1\u00c3\3\2\2\2\u00d1\u00c4\3\2"+
		"\2\2\u00d1\u00c5\3\2\2\2\u00d1\u00c6\3\2\2\2\u00d1\u00c7\3\2\2\2\u00d1"+
		"\u00c8\3\2\2\2\u00d1\u00c9\3\2\2\2\u00d1\u00ca\3\2\2\2\u00d1\u00cb\3\2"+
		"\2\2\u00d1\u00cc\3\2\2\2\u00d1\u00cd\3\2\2\2\u00d1\u00ce\3\2\2\2\u00d1"+
		"\u00cf\3\2\2\2\u00d2%\3\2\2\2\u00d3\u00d8\5$\23\2\u00d4\u00d5\5$\23\2"+
		"\u00d5\u00d6\5(\25\2\u00d6\u00d8\3\2\2\2\u00d7\u00d3\3\2\2\2\u00d7\u00d4"+
		"\3\2\2\2\u00d8\'\3\2\2\2\u00d9\u00da\7\r\2\2\u00da\u00f0\5$\23\2\u00db"+
		"\u00dc\7\17\2\2\u00dc\u00f0\5$\23\2\u00dd\u00de\7\20\2\2\u00de\u00f0\5"+
		"$\23\2\u00df\u00e0\7\21\2\2\u00e0\u00f0\5$\23\2\u00e1\u00e2\7\22\2\2\u00e2"+
		"\u00f0\5$\23\2\u00e3\u00e4\7\23\2\2\u00e4\u00f0\5$\23\2\u00e5\u00e6\7"+
		"\b\2\2\u00e6\u00f0\5$\23\2\u00e7\u00e8\7\t\2\2\u00e8\u00f0\5$\23\2\u00e9"+
		"\u00ea\7\n\2\2\u00ea\u00f0\5$\23\2\u00eb\u00ec\7\13\2\2\u00ec\u00f0\5"+
		"$\23\2\u00ed\u00ee\7\f\2\2\u00ee\u00f0\5$\23\2\u00ef\u00d9\3\2\2\2\u00ef"+
		"\u00db\3\2\2\2\u00ef\u00dd\3\2\2\2\u00ef\u00df\3\2\2\2\u00ef\u00e1\3\2"+
		"\2\2\u00ef\u00e3\3\2\2\2\u00ef\u00e5\3\2\2\2\u00ef\u00e7\3\2\2\2\u00ef"+
		"\u00e9\3\2\2\2\u00ef\u00eb\3\2\2\2\u00ef\u00ed\3\2\2\2\u00f0)\3\2\2\2"+
		"\u00f1\u00f2\t\3\2\2\u00f2+\3\2\2\2\u00f3\u00f4\7\5\2\2\u00f4-\3\2\2\2"+
		"\u00f5\u00f6\7\3\2\2\u00f6/\3\2\2\2\u00f7\u00f8\7o\2\2\u00f8\61\3\2\2"+
		"\2\u00f9\u00fa\7p\2\2\u00fa\63\3\2\2\2\u00fb\u00fc\7J\2\2\u00fc\65\3\2"+
		"\2\2\u00fd\u00fe\7P\2\2\u00fe\67\3\2\2\2\u00ff\u0100\7Q\2\2\u01009\3\2"+
		"\2\2\u0101\u0102\7I\2\2\u0102;\3\2\2\2\u0103\u0104\7q\2\2\u0104=\3\2\2"+
		"\2\u0105\u0109\7\32\2\2\u0106\u0107\7\31\2\2\u0107\u0109\7v\2\2\u0108"+
		"\u0105\3\2\2\2\u0108\u0106\3\2\2\2\u0109?\3\2\2\2\31CNQU\\_jqy}\u0080"+
		"\u0085\u0088\u008f\u009d\u009f\u00a9\u00ae\u00c0\u00d1\u00d7\u00ef\u0108";
	public static final ATN _ATN =
		new ATNDeserializer().deserialize(_serializedATN.toCharArray());
	static {
		_decisionToDFA = new DFA[_ATN.getNumberOfDecisions()];
		for (int i = 0; i < _ATN.getNumberOfDecisions(); i++) {
			_decisionToDFA[i] = new DFA(_ATN.getDecisionState(i), i);
		}
	}
}