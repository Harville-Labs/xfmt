#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Code(pub(crate) u32);

pub(crate) const FIRST_WORD: u32 = 512;

impl Code {
    pub(crate) const STRING: Self = Self(256);
    pub(crate) const F_STRING_WITHOUT_PLACEHOLDERS: Self = Self(257);
    pub(crate) const F_STRING_PIECE: Self = Self(258);
    pub(crate) const PLACEHOLDER_OPEN: Self = Self(259);
    pub(crate) const PLACEHOLDER_CLOSE: Self = Self(260);
    pub(crate) const NUMBER: Self = Self(261);
    pub(crate) const EQUAL: Self = Self(262);
    pub(crate) const STRICT_EQUAL: Self = Self(263);
    pub(crate) const NOT_EQUAL: Self = Self(264);
    pub(crate) const STRICT_NOT_EQUAL: Self = Self(265);
    pub(crate) const AT_MOST: Self = Self(266);
    pub(crate) const AT_LEAST: Self = Self(267);
    pub(crate) const UPDATE: Self = Self(268);
    pub(crate) const WALRUS: Self = Self(269);
    pub(crate) const ARROW: Self = Self(270);
    pub(crate) const NONE: Self = Self(511);

    pub(crate) const fn symbol(byte: u8) -> Self {
        Self(byte as u32)
    }

    pub(crate) fn is(self, byte: u8) -> bool {
        self.0 == u32::from(byte)
    }

    #[inline]
    pub(crate) fn is_any(self, bytes: &[u8]) -> bool {
        self < Self::STRING && bytes.iter().any(|&byte| self.is(byte))
    }

    pub(crate) fn is_string(self) -> bool {
        matches!(
            self,
            Self::STRING | Self::F_STRING_WITHOUT_PLACEHOLDERS | Self::F_STRING_PIECE
        )
    }

    /// Whether the token is always written the same way.
    pub(crate) fn is_symbol(self) -> bool {
        self < Self::STRING || (self > Self::NUMBER && self < Self::NONE)
    }

    pub(crate) fn is_word(self) -> bool {
        self.0 >= FIRST_WORD
    }

    /// Whether the word is in the list below, and not just a name from the source.
    #[inline]
    pub(crate) fn is_listed(self) -> bool {
        self.is_word() && self.0 < FIRST_WORD + LISTED
    }

    pub(crate) fn is_python_name(self) -> bool {
        self > word::YIELD
    }

    pub(crate) fn is_python_builtin(self) -> bool {
        self >= word::ARITHMETIC_ERROR && self <= word::ZIP
    }

    /// Whether the word can start a call that a security rule looks at.
    pub(crate) fn is_risky(self) -> bool {
        (self >= word::SYSTEM && self <= word::TEMPNAM) || matches!(self, word::EVAL | word::EXEC)
    }

    #[inline]
    pub(crate) fn opens(self) -> bool {
        !self.is_word() && (self.is_any(b"([{") || self == Self::PLACEHOLDER_OPEN)
    }

    #[inline]
    pub(crate) fn closes(self) -> bool {
        !self.is_word() && (self.is_any(b")]}") || self == Self::PLACEHOLDER_CLOSE)
    }

    pub(crate) fn ends_python_operand(self) -> bool {
        self.is_python_name()
            || self.is_string()
            || self.is_any(b")]}")
            || matches!(
                self,
                Self::NUMBER | word::NONE | word::TRUE | word::FALSE | Self::PLACEHOLDER_CLOSE
            )
    }
}

macro_rules! words {
    ($($name:ident $text:literal)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[derive(Clone, Copy)]
        enum Position { $($name),* }

        pub(crate) mod word {
            use super::{Code, FIRST_WORD, Position};
            $(pub(crate) const $name: Code = Code(FIRST_WORD + Position::$name as u32);)*
        }

        const LISTED: u32 = [$(Position::$name),*].len() as u32;

        pub(crate) static WORDS: &[(Code, &str)] = &[$((word::$name, $text)),*];
    };
}

words! {
    FALSE "False" NONE "None" TRUE "True" AND "and" AS "as" ASSERT "assert" ASYNC "async"
    AWAIT "await" BREAK "break" CLASS "class" CONTINUE "continue" DEF "def" DEL "del" ELIF "elif"
    ELSE "else" EXCEPT "except" FINALLY "finally" FOR "for" FROM "from" GLOBAL "global" IF "if"
    IMPORT "import" IN "in" IS "is" LAMBDA "lambda" NONLOCAL "nonlocal" NOT "not" OR "or"
    PASS "pass" RAISE "raise" RETURN "return" TRY "try" WHILE "while" WITH "with" YIELD "yield"

    ARITHMETIC_ERROR "ArithmeticError" ASSERTION_ERROR "AssertionError"
    ATTRIBUTE_ERROR "AttributeError" BASE_EXCEPTION "BaseException"
    BASE_EXCEPTION_GROUP "BaseExceptionGroup" BLOCKING_IO_ERROR "BlockingIOError"
    BROKEN_PIPE_ERROR "BrokenPipeError" BUFFER_ERROR "BufferError" BYTES_WARNING "BytesWarning"
    CHILD_PROCESS_ERROR "ChildProcessError" CONNECTION_ABORTED_ERROR "ConnectionAbortedError"
    CONNECTION_ERROR "ConnectionError" CONNECTION_REFUSED_ERROR "ConnectionRefusedError"
    CONNECTION_RESET_ERROR "ConnectionResetError" DEPRECATION_WARNING "DeprecationWarning"
    EOF_ERROR "EOFError" ELLIPSIS "Ellipsis" ENCODING_WARNING "EncodingWarning"
    ENVIRONMENT_ERROR "EnvironmentError" EXCEPTION "Exception" EXCEPTION_GROUP "ExceptionGroup"
    FILE_EXISTS_ERROR "FileExistsError" FILE_NOT_FOUND_ERROR "FileNotFoundError"
    FLOATING_POINT_ERROR "FloatingPointError" FUTURE_WARNING "FutureWarning"
    GENERATOR_EXIT "GeneratorExit" IO_ERROR "IOError" IMPORT_ERROR "ImportError"
    IMPORT_WARNING "ImportWarning" INDENTATION_ERROR "IndentationError" INDEX_ERROR "IndexError"
    INTERRUPTED_ERROR "InterruptedError" IS_A_DIRECTORY_ERROR "IsADirectoryError"
    KEY_ERROR "KeyError" KEYBOARD_INTERRUPT "KeyboardInterrupt" LOOKUP_ERROR "LookupError"
    MEMORY_ERROR "MemoryError" MODULE_NOT_FOUND_ERROR "ModuleNotFoundError"
    NAME_ERROR "NameError" NOT_A_DIRECTORY_ERROR "NotADirectoryError"
    NOT_IMPLEMENTED "NotImplemented" NOT_IMPLEMENTED_ERROR "NotImplementedError"
    OS_ERROR "OSError" OVERFLOW_ERROR "OverflowError"
    PENDING_DEPRECATION_WARNING "PendingDeprecationWarning" PERMISSION_ERROR "PermissionError"
    PROCESS_LOOKUP_ERROR "ProcessLookupError"
    PYTHON_FINALIZATION_ERROR "PythonFinalizationError" RECURSION_ERROR "RecursionError"
    REFERENCE_ERROR "ReferenceError" RESOURCE_WARNING "ResourceWarning"
    RUNTIME_ERROR "RuntimeError" RUNTIME_WARNING "RuntimeWarning"
    STOP_ASYNC_ITERATION "StopAsyncIteration" STOP_ITERATION "StopIteration"
    SYNTAX_ERROR "SyntaxError" SYNTAX_WARNING "SyntaxWarning" SYSTEM_ERROR "SystemError"
    SYSTEM_EXIT "SystemExit" TAB_ERROR "TabError" TIMEOUT_ERROR "TimeoutError"
    TYPE_ERROR "TypeError" UNBOUND_LOCAL_ERROR "UnboundLocalError"
    UNICODE_DECODE_ERROR "UnicodeDecodeError" UNICODE_ENCODE_ERROR "UnicodeEncodeError"
    UNICODE_ERROR "UnicodeError" UNICODE_TRANSLATE_ERROR "UnicodeTranslateError"
    UNICODE_WARNING "UnicodeWarning" USER_WARNING "UserWarning" VALUE_ERROR "ValueError"
    WARNING "Warning" WINDOWS_ERROR "WindowsError" ZERO_DIVISION_ERROR "ZeroDivisionError"
    ANNOTATIONS "__annotations__" BUILD_CLASS "__build_class__" BUILTINS "__builtins__"
    DUNDER_CLASS "__class__" DEBUG "__debug__" DOC "__doc__" DUNDER_DICT "__dict__"
    DUNDER_FILE "__file__" DUNDER_IMPORT "__import__" LOADER "__loader__" DUNDER_MODULE "__module__"
    DUNDER_NAME "__name__" PACKAGE "__package__" DUNDER_PATH "__path__" QUALNAME "__qualname__"
    SPEC "__spec__" WARNING_REGISTRY "__warningregistry__" UNDERSCORE "_"
    ABS "abs" AITER "aiter" ALL "all" ANEXT "anext" ANY "any" ASCII "ascii" BIN "bin" BOOL "bool"
    BREAKPOINT "breakpoint" BYTEARRAY "bytearray" BYTES "bytes" CALLABLE "callable" CHR "chr"
    CLASSMETHOD "classmethod" COMPILE "compile" COMPLEX "complex" COPYRIGHT "copyright"
    CREDITS "credits" DELATTR "delattr" DICT "dict" DIR "dir" DISPLAY "display" DIVMOD "divmod"
    ENUMERATE "enumerate" EVAL "eval" EXEC "exec" EXIT "exit" FILTER "filter" FLOAT "float"
    FORMAT "format" FROZENSET "frozenset" GETATTR "getattr" GLOBALS "globals" HASATTR "hasattr"
    HASH "hash" HELP "help" HEX "hex" ID "id" INPUT "input" INT "int" ISINSTANCE "isinstance"
    ISSUBCLASS "issubclass" ITER "iter" LEN "len" LICENSE "license" LIST "list" LOCALS "locals"
    MAP "map" MAX "max" MEMORYVIEW "memoryview" MIN "min" NEXT "next" OBJECT "object" OCT "oct"
    OPEN "open" ORD "ord" POW "pow" PRINT "print" PROPERTY "property" QUIT "quit" RANGE "range"
    REPR "repr" REVEAL_LOCALS "reveal_locals" REVEAL_TYPE "reveal_type" REVERSED "reversed"
    ROUND "round" SET "set" SETATTR "setattr" SLICE "slice" SORTED "sorted"
    STATICMETHOD "staticmethod" STR "str" SUM "sum" SUPER "super" TUPLE "tuple" TYPE "type"
    VARS "vars" ZIP "zip"

    MATCH "match" CASE "case" DUNDER_ALL "__all__"
    FUTURE "__future__" LITERAL "Literal"
    TIME "time" SLEEP "sleep" NAN "nan" NAN_UPPER "NAN" NAN_TITLE "NaN" MATH "math"
    NP "np" NUMPY "numpy" ASYNCIO "asyncio" CREATE_TASK "create_task" ENSURE_FUTURE "ensure_future"
    UTCNOW "utcnow" UTCFROMTIMESTAMP "utcfromtimestamp" ASSERT_RAISES "assertRaises" RAISES "raises"
    DEFAULTDICT "defaultdict" DEQUE "deque" ORDERED_DICT "OrderedDict" COUNTER "Counter"
    SUPPRESS "suppress" CAST "cast" TYPE_ALIAS "TypeAlias" TYPE_ALIAS_TYPE "TypeAliasType"
    FORWARD_REF "ForwardRef" NAMED_TUPLE "NamedTuple" TYPED_DICT "TypedDict" OPTIONAL "Optional" UNION "Union"
    TYPING_LIST "List" TYPING_DICT "Dict" TYPING_TUPLE "Tuple" TYPING_TYPE "Type" DATETIME "datetime"
    ITERABLE "Iterable" SEQUENCE "Sequence" MAPPING "Mapping" COLLECTION "Collection"
    CONTAINER "Container" ABSTRACT_SET "AbstractSet" TYPE_VAR "TypeVar" NEW_TYPE "NewType"

    CATCH "catch" DEFAULT "default" DO "do"
    EXPORT "export" FN "fn" FUNCTION "function" GETS "gets" GOTO "goto" IFDEF "ifdef" IFNDEF "ifndef"
    LET "let" LOOP "loop" NEW "new" NULL "null"
    ONCE "once" PRAGMA "pragma"
    SELECT "select" SPRINTF "sprintf" STRCAT "strcat"
    STRCPY "strcpy" STRUCT "struct" SWITCH "switch" THROW "throw" TYPEOF "typeof"
    UNDEFINED "undefined" UNREACHABLE "unreachable" UNSAFE "unsafe" VAR "var"
    VSPRINTF "vsprintf" LOWER_TRUE "true" LOWER_FALSE "false"
    ENUM "enum" INTERFACE "interface"
    NAMESPACE "namespace" NTH "nth" OF "of" PROMISE "Promise"
    MEMSET "memset" REACT "React" USING "using" STD "std" UNION_TYPE "union"
    DECLARE "declare" EXTENDS "extends" CONST "const" MUT "mut" GET "get" SNPRINTF "snprintf"

    SYSTEM "system" POPEN "popen" GETOUTPUT "getoutput" GETSTATUSOUTPUT "getstatusoutput"
    CREATE_SUBPROCESS_SHELL "create_subprocess_shell" SHELL "shell" RUN "run" CALL "call"
    CHECK_CALL "check_call" CHECK_OUTPUT "check_output" POPEN_CLASS "Popen" EXEC_SYNC "execSync"
    EXEC_ASYNC "execAsync" SPAWN "spawn" SPAWN_SYNC "spawnSync" EXEC_FILE "execFile"
    EXEC_FILE_SYNC "execFileSync" COMMAND "Command" FUNCTION_CLASS "Function"
    EXECUTE "execute" EXECUTEMANY "executemany" EXECUTESCRIPT "executescript" QUERY "query"
    QUERY_AS "query_as" QUERY_RAW "query_raw" EXECUTE_RAW "execute_raw" RAW "raw"
    PREPARE "prepare" QUERY_RAW_UNSAFE "$queryRawUnsafe" EXECUTE_RAW_UNSAFE "$executeRawUnsafe"
    EXEC_DRIVER_SQL "exec_driver_sql" READ_SQL "read_sql" READ_SQL_QUERY "read_sql_query" LOAD "load" LOADS "loads"
    UNSAFE_LOAD "unsafe_load" WEIGHTS_ONLY "weights_only" ALLOW_PICKLE "allow_pickle"
    ACCEPT_INVALID_CERTS "danger_accept_invalid_certs"
    ACCEPT_INVALID_HOSTNAMES "danger_accept_invalid_hostnames"
    CURL_VERIFY_PEER "CURLOPT_SSL_VERIFYPEER" CURL_VERIFY_HOST "CURLOPT_SSL_VERIFYHOST"
    VERIFY "verify" UNVERIFIED_CONTEXT "_create_unverified_context" VERIFY_MODE "verify_mode"
    REJECT_UNAUTHORIZED "rejectUnauthorized" NODE_TLS "NODE_TLS_REJECT_UNAUTHORIZED"
    INNER_HTML "innerHTML" OUTER_HTML "outerHTML" DANGEROUS_HTML "__html" WRITE "write"
    WRITELN "writeln" INSERT_ADJACENT_HTML "insertAdjacentHTML" RANDOM "random"
    MATH_OBJECT "Math" HASHLIB "hashlib" MD5 "md5" SHA1 "sha1" SHELVE "shelve" CREATE_HASH "createHash"
    CREATE_SIGN "createSign"
    MKTEMP "mktemp" TMPNAM "tmpnam" RAND "rand" MERSENNE "mt19937"
    MERSENNE_64 "mt19937_64" FASTRAND "fastrand" SMALL_RNG "SmallRng" MD5_C "MD5" SHA1_C "SHA1"
    MD5_UPDATE "MD5_Update" SHA1_UPDATE "SHA1_Update" COMMON_MD5 "CC_MD5" COMMON_SHA1 "CC_SHA1"
    MD5_RUST "Md5" SHA1_RUST "Sha1" TEMPNAM "tempnam"

    CERT_NONE "CERT_NONE"
    UNWRAP "unwrap" LOCK "lock" CREATE "create" STATIC "static" INCLUDE "include" DEFINE "define"
    UNDEF "undef" ENDIF "endif" REALLOC "realloc" SCANF "scanf" SSCANF "sscanf" FSCANF "fscanf"
    READ "read" TEST "test" RSTEST "rstest" BENCH "bench" CFG "cfg" IGNORE "ignore"
    VEC "Vec" STRING "String" PATH_BUF "PathBuf"

    STRIP "strip" LSTRIP "lstrip" RSTRIP "rstrip" LOG_DEBUG "debug" LOG_INFO "info"
    LOG_WARNING "warning" LOG_ERROR "error" LOG_CRITICAL "critical" LOG_EXCEPTION "exception"
    CONSOLE "console" IMPLEMENTS "implements" EXPECT "expect" SOME "some" EVERY "every" FIND "find" FIND_INDEX "findIndex"
    FUN "fun" FUNC "func" IMPL "impl" IT "it" LOG "log" NULLPTR "nullptr" REQUESTS "requests" TIMEOUT "timeout"
    ALLOW "allow" MAP_ERR "map_err" STATUS "status" OUTPUT "output"
    SUBPROCESS "subprocess" EXTRACT "extract" EXTRACTALL "extractall"
    FETCH "fetch"
}
